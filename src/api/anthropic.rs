use anyhow::{Context, Result, bail};
use futures::StreamExt;
use reqwest::Client;
use tokio::sync::mpsc;

use super::LlmProvider;
use super::sse::SseParser;
use super::types::*;
use crate::tui::Event;

const ANTHROPIC_MODELS: &[&str] = &[
    "claude-opus-4-6",
    "claude-sonnet-4-5-20250929",
    "claude-haiku-4-5-20251001",
    "claude-opus-4-5-20251101",
    "claude-opus-4-1-20250805",
    "claude-sonnet-4-20250514",
    "claude-opus-4-20250514",
    "claude-3-7-sonnet-20250219",
    "claude-3-haiku-20240307",
];

pub struct AnthropicProvider {
    client: Client,
    api_key: String,
    pub model: String,
    base_url: String,
}

impl AnthropicProvider {
    pub fn new(api_key: String, model: Option<String>, base_url: Option<String>) -> Self {
        Self {
            client: Client::new(),
            api_key,
            model: model.unwrap_or_else(|| "claude-sonnet-4-20250514".into()),
            base_url: base_url.unwrap_or_else(|| "https://api.anthropic.com".into()),
        }
    }
}

#[async_trait::async_trait]
impl LlmProvider for AnthropicProvider {
    fn model_name(&self) -> &str {
        &self.model
    }

    fn set_model(&mut self, model: String) {
        self.model = model;
    }

    fn available_models(&self) -> &[&str] {
        ANTHROPIC_MODELS
    }

    async fn stream(
        &self,
        messages: &[Message],
        system: Option<&str>,
        tools: &[ToolDefinition],
        event_tx: mpsc::UnboundedSender<Event>,
    ) -> Result<Message> {
        let mut body = serde_json::json!({
            "model": &self.model,
            "max_tokens": 8192,
            "stream": true,
            "messages": messages,
        });

        if let Some(sys) = system {
            body["system"] = serde_json::json!(sys);
        }

        if !tools.is_empty() {
            body["tools"] = serde_json::json!(tools);
        }

        let url = format!("{}/v1/messages", self.base_url);

        let resp = self
            .client
            .post(&url)
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", "2023-06-01")
            .header("content-type", "application/json")
            .json(&body)
            .send()
            .await
            .context("Failed to send request to Anthropic API")?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body_text = resp.text().await.unwrap_or_default();
            bail!("Anthropic API error {status}: {body_text}");
        }

        // Process SSE stream
        let mut parser = SseParser::new();
        let mut result_content: Vec<ContentBlock> = Vec::new();
        let mut current_text = String::new();
        let mut current_tool_use: Option<(String, String, String)> = None; // (id, name, json_buf)
        let mut input_tokens: u64 = 0;
        let mut output_tokens: u64 = 0;
        let mut stop_reason: Option<String> = None;

        let mut byte_stream = resp.bytes_stream();
        let mut line_buf = String::new();

        while let Some(chunk) = byte_stream.next().await {
            let chunk = chunk.context("Error reading stream chunk")?;
            let chunk_str = String::from_utf8_lossy(&chunk);

            for ch in chunk_str.chars() {
                if ch == '\n' {
                    if let Some((event_type, data)) = parser.feed_line(&line_buf) {
                        handle_sse_event(
                            &event_type,
                            &data,
                            &event_tx,
                            &mut result_content,
                            &mut current_text,
                            &mut current_tool_use,
                            &mut input_tokens,
                            &mut output_tokens,
                            &mut stop_reason,
                        )?;
                    }
                    line_buf.clear();
                } else if ch != '\r' {
                    line_buf.push(ch);
                }
            }
        }

        // Flush any remaining line
        if !line_buf.is_empty() {
            if let Some((event_type, data)) = parser.feed_line(&line_buf) {
                handle_sse_event(
                    &event_type,
                    &data,
                    &event_tx,
                    &mut result_content,
                    &mut current_text,
                    &mut current_tool_use,
                    &mut input_tokens,
                    &mut output_tokens,
                    &mut stop_reason,
                )?;
            }
        }

        let _ = event_tx.send(Event::StreamDone { input_tokens, output_tokens });

        Ok(Message {
            role: "assistant".into(),
            content: result_content,
        })
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_sse_event(
    event_type: &str,
    data: &str,
    event_tx: &mpsc::UnboundedSender<Event>,
    result_content: &mut Vec<ContentBlock>,
    current_text: &mut String,
    current_tool_use: &mut Option<(String, String, String)>,
    input_tokens: &mut u64,
    output_tokens: &mut u64,
    stop_reason: &mut Option<String>,
) -> Result<()> {
    let json: serde_json::Value =
        serde_json::from_str(data).context("Failed to parse SSE data")?;

    match event_type {
        "message_start" => {
            if let Some(usage) = json.get("message").and_then(|m| m.get("usage")) {
                *input_tokens = usage
                    .get("input_tokens")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
            }
        }
        "content_block_start" => {
            if let Some(cb) = json.get("content_block") {
                let cb_type = cb.get("type").and_then(|t| t.as_str()).unwrap_or("");
                match cb_type {
                    "text" => {
                        *current_text = String::new();
                    }
                    "tool_use" => {
                        let id = cb
                            .get("id")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        let name = cb
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        *current_tool_use = Some((id, name, String::new()));
                    }
                    _ => {}
                }
            }
        }
        "content_block_delta" => {
            if let Some(delta) = json.get("delta") {
                let delta_type = delta.get("type").and_then(|t| t.as_str()).unwrap_or("");
                match delta_type {
                    "text_delta" => {
                        if let Some(text) = delta.get("text").and_then(|t| t.as_str()) {
                            current_text.push_str(text);
                            let _ = event_tx.send(Event::StreamDelta(text.to_string()));
                        }
                    }
                    "input_json_delta" => {
                        if let Some(json_str) =
                            delta.get("partial_json").and_then(|t| t.as_str())
                        {
                            if let Some((_, _, buf)) = current_tool_use {
                                buf.push_str(json_str);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        "content_block_stop" => {
            if let Some((id, name, json_buf)) = current_tool_use.take() {
                let input: serde_json::Value = if json_buf.is_empty() {
                    serde_json::json!({})
                } else {
                    serde_json::from_str(&json_buf).unwrap_or(serde_json::json!({}))
                };
                // Notify about tool use
                let _ = event_tx.send(Event::StreamDelta(format!(
                    "\n[Tool Use: {name}]\n"
                )));
                result_content.push(ContentBlock::ToolUse { id, name, input });
            } else if !current_text.is_empty() {
                result_content.push(ContentBlock::Text {
                    text: std::mem::take(current_text),
                });
            }
        }
        "message_delta" => {
            if let Some(usage) = json.get("usage") {
                *output_tokens = usage
                    .get("output_tokens")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
            }
            if let Some(delta) = json.get("delta") {
                if let Some(reason) = delta.get("stop_reason").and_then(|r| r.as_str()) {
                    *stop_reason = Some(reason.to_string());
                }
            }
        }
        "message_stop" => {
            // Stream complete
        }
        "ping" | "error" => {
            if event_type == "error" {
                let err_msg = json
                    .get("error")
                    .and_then(|e| e.get("message"))
                    .and_then(|m| m.as_str())
                    .unwrap_or("Unknown error");
                let _ = event_tx.send(Event::StreamError(err_msg.to_string()));
            }
        }
        _ => {}
    }

    Ok(())
}
