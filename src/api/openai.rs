use anyhow::{Context, Result, bail};
use futures::StreamExt;
use reqwest::Client;
use serde_json::json;
use tokio::sync::mpsc;

use super::LlmProvider;
use super::sse::SseParser;
use super::types::*;
use crate::tui::Event;

const OPENAI_MODELS: &[&str] = &[
    "gpt-4o",
    "gpt-4o-mini",
    "gpt-4.1",
    "gpt-4.1-mini",
    "gpt-4.1-nano",
    "o3",
    "o3-mini",
    "o4-mini",
    "o1",
];

pub struct OpenAiProvider {
    client: Client,
    api_key: String,
    pub model: String,
    base_url: String,
}

impl OpenAiProvider {
    pub fn new(api_key: String, model: Option<String>, base_url: Option<String>) -> Self {
        Self {
            client: Client::new(),
            api_key,
            model: model.unwrap_or_else(|| "gpt-4o".into()),
            base_url: base_url.unwrap_or_else(|| "https://api.openai.com/v1".into()),
        }
    }

    /// Convert our Message format to OpenAI format
    fn convert_messages(messages: &[Message], system: Option<&str>) -> Vec<serde_json::Value> {
        let mut oai_msgs = Vec::new();

        if let Some(sys) = system {
            oai_msgs.push(json!({
                "role": "system",
                "content": sys,
            }));
        }

        for msg in messages {
            match msg.role.as_str() {
                "user" => {
                    // Collect text and tool_result blocks
                    let mut parts = Vec::new();
                    for block in &msg.content {
                        match block {
                            ContentBlock::Text { text } => {
                                parts.push(json!({"type": "text", "text": text}));
                            }
                            ContentBlock::ToolResult { tool_use_id, content, is_error: _ } => {
                                oai_msgs.push(json!({
                                    "role": "tool",
                                    "tool_call_id": tool_use_id,
                                    "content": content,
                                }));
                                continue;
                            }
                            _ => {}
                        }
                    }
                    if !parts.is_empty() {
                        if parts.len() == 1 {
                            if let Some(text) = parts[0].get("text") {
                                oai_msgs.push(json!({
                                    "role": "user",
                                    "content": text,
                                }));
                            }
                        } else {
                            oai_msgs.push(json!({
                                "role": "user",
                                "content": parts,
                            }));
                        }
                    }
                }
                "assistant" => {
                    let mut content_text = String::new();
                    let mut tool_calls = Vec::new();

                    for block in &msg.content {
                        match block {
                            ContentBlock::Text { text } => {
                                content_text.push_str(text);
                            }
                            ContentBlock::ToolUse { id, name, input } => {
                                tool_calls.push(json!({
                                    "id": id,
                                    "type": "function",
                                    "function": {
                                        "name": name,
                                        "arguments": input.to_string(),
                                    }
                                }));
                            }
                            _ => {}
                        }
                    }

                    let mut obj = json!({
                        "role": "assistant",
                    });
                    if !content_text.is_empty() {
                        obj["content"] = json!(content_text);
                    }
                    if !tool_calls.is_empty() {
                        obj["tool_calls"] = json!(tool_calls);
                    }
                    oai_msgs.push(obj);
                }
                _ => {}
            }
        }

        oai_msgs
    }

    /// Convert our ToolDefinition to OpenAI function format
    fn convert_tools(tools: &[ToolDefinition]) -> Vec<serde_json::Value> {
        tools
            .iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "function": {
                        "name": t.name,
                        "description": t.description,
                        "parameters": t.input_schema,
                    }
                })
            })
            .collect()
    }
}

#[async_trait::async_trait]
impl LlmProvider for OpenAiProvider {
    fn model_name(&self) -> &str {
        &self.model
    }

    fn set_model(&mut self, model: String) {
        self.model = model;
    }

    fn available_models(&self) -> &[&str] {
        OPENAI_MODELS
    }

    async fn stream(
        &self,
        messages: &[Message],
        system: Option<&str>,
        tools: &[ToolDefinition],
        event_tx: mpsc::UnboundedSender<Event>,
    ) -> Result<Message> {
        let oai_messages = Self::convert_messages(messages, system);

        let mut body = json!({
            "model": &self.model,
            "messages": oai_messages,
            "stream": true,
            "stream_options": {"include_usage": true},
        });

        if !tools.is_empty() {
            body["tools"] = json!(Self::convert_tools(tools));
        }

        let url = format!("{}/chat/completions", self.base_url.trim_end_matches('/'));

        let resp = self
            .client
            .post(&url)
            .header("Authorization", format!("Bearer {}", self.api_key))
            .header("Content-Type", "application/json")
            .json(&body)
            .send()
            .await
            .context("Failed to send request to OpenAI API")?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body_text = resp.text().await.unwrap_or_default();
            bail!("OpenAI API error {status}: {body_text}");
        }

        let mut parser = SseParser::new();
        let mut result_text = String::new();
        let mut tool_calls: std::collections::HashMap<usize, (String, String, String)> =
            std::collections::HashMap::new();
        let mut input_tokens: u64 = 0;
        let mut output_tokens: u64 = 0;

        let mut byte_stream = resp.bytes_stream();
        let mut line_buf = String::new();

        while let Some(chunk) = byte_stream.next().await {
            let chunk = chunk.context("Error reading stream chunk")?;
            let chunk_str = String::from_utf8_lossy(&chunk);

            for ch in chunk_str.chars() {
                if ch == '\n' {
                    if let Some((_event_type, data)) = parser.feed_line(&line_buf) {
                        if data == "[DONE]" {
                            break;
                        }

                        let json: serde_json::Value = match serde_json::from_str(&data) {
                            Ok(v) => v,
                            Err(_) => {
                                line_buf.clear();
                                continue;
                            }
                        };

                        // Handle usage info
                        if let Some(usage) = json.get("usage") {
                            input_tokens = usage
                                .get("prompt_tokens")
                                .and_then(|v| v.as_u64())
                                .unwrap_or(0);
                            output_tokens = usage
                                .get("completion_tokens")
                                .and_then(|v| v.as_u64())
                                .unwrap_or(0);
                        }

                        // Process choices
                        if let Some(choices) = json.get("choices").and_then(|c| c.as_array()) {
                            for choice in choices {
                                if let Some(delta) = choice.get("delta") {
                                    // Text content
                                    if let Some(content) =
                                        delta.get("content").and_then(|c| c.as_str())
                                    {
                                        result_text.push_str(content);
                                        let _ = event_tx
                                            .send(Event::StreamDelta(content.to_string()));
                                    }

                                    // Tool calls
                                    if let Some(tcs) =
                                        delta.get("tool_calls").and_then(|t| t.as_array())
                                    {
                                        for tc in tcs {
                                            let index =
                                                tc.get("index").and_then(|i| i.as_u64()).unwrap_or(0)
                                                    as usize;
                                            let entry = tool_calls
                                                .entry(index)
                                                .or_insert_with(|| {
                                                    let id = tc
                                                        .get("id")
                                                        .and_then(|i| i.as_str())
                                                        .unwrap_or("")
                                                        .to_string();
                                                    let name = tc
                                                        .get("function")
                                                        .and_then(|f| f.get("name"))
                                                        .and_then(|n| n.as_str())
                                                        .unwrap_or("")
                                                        .to_string();
                                                    (id, name, String::new())
                                                });
                                            if let Some(args) = tc
                                                .get("function")
                                                .and_then(|f| f.get("arguments"))
                                                .and_then(|a| a.as_str())
                                            {
                                                entry.2.push_str(args);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    line_buf.clear();
                } else if ch != '\r' {
                    line_buf.push(ch);
                }
            }
        }

        let _ = event_tx.send(Event::StreamDone {
            input_tokens,
            output_tokens,
        });

        // Build result message
        let mut content_blocks = Vec::new();
        if !result_text.is_empty() {
            content_blocks.push(ContentBlock::Text { text: result_text });
        }
        // Sort tool calls by index
        let mut sorted_calls: Vec<_> = tool_calls.into_iter().collect();
        sorted_calls.sort_by_key(|(idx, _)| *idx);
        for (_, (id, name, args_json)) in sorted_calls {
            let input: serde_json::Value = serde_json::from_str(&args_json).unwrap_or(json!({}));
            let _ = event_tx.send(Event::StreamDelta(format!("\n[Tool Use: {name}]\n")));
            content_blocks.push(ContentBlock::ToolUse { id, name, input });
        }

        Ok(Message {
            role: "assistant".into(),
            content: content_blocks,
        })
    }
}
