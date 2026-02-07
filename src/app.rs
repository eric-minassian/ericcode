use std::collections::HashSet;
use std::sync::Arc;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use tokio::sync::mpsc;
use tui_textarea::TextArea;

use crate::api::LlmProvider;
use crate::api::types::{self as api_types, ContentBlock, ToolDefinition};
use crate::conversation::SavedConversation;
use crate::session::SessionManager;
use crate::tools::ToolRegistry;
use crate::tui::Event;
use crate::ui::confirm_dialog::ConfirmDialog;

pub struct SlashCommand {
    pub name: &'static str,
    pub description: &'static str,
    pub usage: Option<&'static str>,
}

pub const SLASH_COMMANDS: &[SlashCommand] = &[
    SlashCommand { name: "/help", description: "Show available commands", usage: None },
    SlashCommand { name: "/clear", description: "Clear conversation history", usage: None },
    SlashCommand { name: "/save", description: "Save current conversation", usage: None },
    SlashCommand { name: "/sessions", description: "List saved sessions", usage: None },
    SlashCommand { name: "/load", description: "Load a saved session", usage: Some("<id>") },
    SlashCommand { name: "/model", description: "Show or change model", usage: Some("[name]") },
    SlashCommand { name: "/compact", description: "Remove tool results to reduce context", usage: None },
    SlashCommand { name: "/cost", description: "Show token usage and estimated cost", usage: None },
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MessageRole {
    User,
    Assistant,
    System,
}

#[derive(Debug, Clone)]
pub struct DisplayMessage {
    pub role: MessageRole,
    pub content: String,
}

struct PendingToolCall {
    id: String,
    name: String,
    input: serde_json::Value,
}

pub struct App {
    pub messages: Vec<DisplayMessage>,
    pub api_messages: Vec<api_types::Message>,
    pub textarea: TextArea<'static>,
    pub scroll_offset: usize,
    pub auto_scroll: bool,
    pub should_quit: bool,
    pub is_streaming: bool,
    pub tick_count: usize,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub provider: Option<Arc<dyn LlmProvider>>,
    pub system_prompt: Option<String>,
    pub tool_definitions: Vec<ToolDefinition>,
    pub confirm_dialog: Option<ConfirmDialog>,
    pub tool_registry: Option<Arc<ToolRegistry>>,
    pub conversation: Option<SavedConversation>,
    pub active_provider_name: String,
    always_allowed_tools: HashSet<String>,
    pending_tool_calls: Vec<PendingToolCall>,
    pending_tool_index: usize,
    event_tx: mpsc::UnboundedSender<Event>,
    pub autocomplete_matches: Vec<usize>,  // indices into SLASH_COMMANDS
    pub autocomplete_selected: usize,
    pub arg_autocomplete_suggestions: Vec<String>,
    pub arg_autocomplete_selected: usize,
}

impl App {
    pub fn new(event_tx: mpsc::UnboundedSender<Event>) -> Self {
        let mut textarea = TextArea::default();
        textarea.set_cursor_line_style(ratatui::style::Style::default());

        Self {
            messages: vec![DisplayMessage {
                role: MessageRole::System,
                content: "Welcome to ericcode! Type a message and press Enter. Use /help for commands.".into(),
            }],
            api_messages: Vec::new(),
            textarea,
            scroll_offset: 0,
            auto_scroll: true,
            should_quit: false,
            is_streaming: false,
            tick_count: 0,
            input_tokens: 0,
            output_tokens: 0,
            provider: None,
            system_prompt: Some("You are a helpful coding assistant. Be concise and precise. You have access to tools for reading, writing, and editing files, running bash commands, and searching with glob and grep patterns.".into()),
            tool_definitions: Vec::new(),
            confirm_dialog: None,
            tool_registry: None,
            conversation: None,
            active_provider_name: "anthropic".into(),
            always_allowed_tools: HashSet::new(),
            pending_tool_calls: Vec::new(),
            pending_tool_index: 0,
            event_tx,
            autocomplete_matches: Vec::new(),
            autocomplete_selected: 0,
            arg_autocomplete_suggestions: Vec::new(),
            arg_autocomplete_selected: 0,
        }
    }

    pub fn model_name(&self) -> &str {
        self.provider
            .as_ref()
            .map(|p| p.model_name())
            .unwrap_or("echo")
    }

    pub fn current_input(&self) -> String {
        self.textarea.lines().join("\n")
    }

    fn update_autocomplete(&mut self) {
        let input = self.current_input();

        // Check for /model argument autocomplete first
        if let Some(arg) = input.strip_prefix("/model ") {
            self.autocomplete_matches.clear();
            self.autocomplete_selected = 0;

            if let Some(provider) = &self.provider {
                let models: Vec<String> = provider
                    .available_models()
                    .iter()
                    .filter(|m| m.starts_with(arg))
                    .map(|m| m.to_string())
                    .collect();
                self.arg_autocomplete_suggestions = models;
                if self.arg_autocomplete_selected >= self.arg_autocomplete_suggestions.len() {
                    self.arg_autocomplete_selected = 0;
                }
            }
            return;
        }

        // Clear arg autocomplete when not in /model context
        self.arg_autocomplete_suggestions.clear();
        self.arg_autocomplete_selected = 0;

        if input == "/" {
            // Show all commands when just "/" is typed
            self.autocomplete_matches = (0..SLASH_COMMANDS.len()).collect();
            self.autocomplete_selected = 0;
        } else if input.starts_with('/') && !input.contains(' ') {
            let prefix = input.to_lowercase();
            self.autocomplete_matches = SLASH_COMMANDS
                .iter()
                .enumerate()
                .filter(|(_, cmd)| cmd.name.starts_with(&prefix) && cmd.name != prefix)
                .map(|(i, _)| i)
                .collect();
            if self.autocomplete_selected >= self.autocomplete_matches.len() {
                self.autocomplete_selected = 0;
            }
        } else {
            self.autocomplete_matches.clear();
            self.autocomplete_selected = 0;
        }
    }

    /// Restore conversation from a saved session
    pub fn restore_conversation(&mut self, conv: SavedConversation) {
        // Rebuild display messages from API messages
        for msg in &conv.messages {
            let role = match msg.role.as_str() {
                "user" => MessageRole::User,
                "assistant" => MessageRole::Assistant,
                _ => MessageRole::System,
            };
            // Only show text content in display
            let content = msg.text_content();
            if !content.is_empty() {
                self.messages.push(DisplayMessage { role, content });
            }
        }

        self.api_messages = conv.messages.clone();
        self.input_tokens = conv.input_tokens;
        self.output_tokens = conv.output_tokens;
        if let Some(sp) = &conv.system_prompt {
            self.system_prompt = Some(sp.clone());
        }
        self.conversation = Some(conv);
        self.auto_scroll = true;
    }

    pub fn handle_event(&mut self, event: Event) {
        match event {
            Event::Key(key) => self.handle_key(key),
            Event::Tick => {
                self.tick_count = self.tick_count.wrapping_add(1);
            }
            Event::Render | Event::Resize(_, _) | Event::Mouse(_) => {}
            Event::Quit => self.should_quit = true,
            Event::StreamDelta(delta) => {
                if let Some(msg) = self.messages.last_mut() {
                    if msg.role == MessageRole::Assistant {
                        msg.content.push_str(&delta);
                        self.auto_scroll = true;
                    }
                }
            }
            Event::StreamDone { input_tokens, output_tokens } => {
                self.is_streaming = false;
                self.input_tokens += input_tokens;
                self.output_tokens += output_tokens;
            }
            Event::StreamComplete(api_message) => {
                let tool_uses: Vec<PendingToolCall> = api_message
                    .content
                    .iter()
                    .filter_map(|block| match block {
                        ContentBlock::ToolUse { id, name, input } => Some(PendingToolCall {
                            id: id.clone(),
                            name: name.clone(),
                            input: input.clone(),
                        }),
                        _ => None,
                    })
                    .collect();

                self.api_messages.push(api_message);

                if !tool_uses.is_empty() {
                    self.pending_tool_calls = tool_uses;
                    self.pending_tool_index = 0;
                    self.process_next_tool_call();
                } else {
                    // No tool calls - auto-save conversation
                    self.auto_save();
                }
            }
            Event::StreamError(err) => {
                self.is_streaming = false;
                self.messages.push(DisplayMessage {
                    role: MessageRole::System,
                    content: format!("Error: {err}"),
                });
                self.auto_scroll = true;
            }
            Event::ToolResult { tool_use_id, content, is_error } => {
                self.handle_tool_result(tool_use_id, content, is_error);
            }
        }
    }

    fn handle_key(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.should_quit = true;
            return;
        }

        if self.confirm_dialog.is_some() {
            match key.code {
                KeyCode::Char('y') | KeyCode::Char('Y') => {
                    self.confirm_dialog = None;
                    self.execute_current_tool_call();
                }
                KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                    self.confirm_dialog = None;
                    self.deny_current_tool_call();
                }
                KeyCode::Char('a') | KeyCode::Char('A') => {
                    if let Some(call) = self.pending_tool_calls.get(self.pending_tool_index) {
                        self.always_allowed_tools.insert(call.name.clone());
                    }
                    self.confirm_dialog = None;
                    self.execute_current_tool_call();
                }
                _ => {}
            }
            return;
        }

        if self.is_streaming {
            return;
        }

        match key.code {
            KeyCode::PageUp => {
                self.scroll_offset = self.scroll_offset.saturating_sub(10);
                self.auto_scroll = false;
                return;
            }
            KeyCode::PageDown => {
                self.scroll_offset = self.scroll_offset.saturating_add(10);
                self.auto_scroll = true;
                return;
            }
            _ => {}
        }

        // When autocomplete is open, handle navigation keys
        if !self.autocomplete_matches.is_empty() {
            match key.code {
                KeyCode::Tab => {
                    let idx = self.autocomplete_matches[self.autocomplete_selected];
                    let cmd_name = SLASH_COMMANDS[idx].name;
                    self.textarea = TextArea::default();
                    self.textarea.set_cursor_line_style(ratatui::style::Style::default());
                    self.textarea.insert_str(cmd_name);
                    self.autocomplete_matches.clear();
                    self.autocomplete_selected = 0;
                    return;
                }
                KeyCode::Down => {
                    if self.autocomplete_selected + 1 < self.autocomplete_matches.len() {
                        self.autocomplete_selected += 1;
                    } else {
                        self.autocomplete_selected = 0;
                    }
                    return;
                }
                KeyCode::Up => {
                    if self.autocomplete_selected > 0 {
                        self.autocomplete_selected -= 1;
                    } else {
                        self.autocomplete_selected = self.autocomplete_matches.len() - 1;
                    }
                    return;
                }
                KeyCode::Esc => {
                    self.autocomplete_matches.clear();
                    self.autocomplete_selected = 0;
                    return;
                }
                _ => {} // fall through to normal handling
            }
        }

        // When model arg autocomplete is open, handle navigation keys
        if !self.arg_autocomplete_suggestions.is_empty() {
            match key.code {
                KeyCode::Tab => {
                    let model = self.arg_autocomplete_suggestions[self.arg_autocomplete_selected].clone();
                    self.textarea = TextArea::default();
                    self.textarea.set_cursor_line_style(ratatui::style::Style::default());
                    self.textarea.insert_str(format!("/model {model}"));
                    self.arg_autocomplete_suggestions.clear();
                    self.arg_autocomplete_selected = 0;
                    return;
                }
                KeyCode::Down => {
                    if self.arg_autocomplete_selected + 1 < self.arg_autocomplete_suggestions.len() {
                        self.arg_autocomplete_selected += 1;
                    } else {
                        self.arg_autocomplete_selected = 0;
                    }
                    return;
                }
                KeyCode::Up => {
                    if self.arg_autocomplete_selected > 0 {
                        self.arg_autocomplete_selected -= 1;
                    } else {
                        self.arg_autocomplete_selected = self.arg_autocomplete_suggestions.len() - 1;
                    }
                    return;
                }
                KeyCode::Esc => {
                    self.arg_autocomplete_suggestions.clear();
                    self.arg_autocomplete_selected = 0;
                    return;
                }
                _ => {} // fall through to normal handling
            }
        }

        if key.code == KeyCode::Enter && !key.modifiers.contains(KeyModifiers::SHIFT) {
            let lines: Vec<String> = self.textarea.lines().to_vec();
            let text = lines.join("\n").trim().to_string();
            if !text.is_empty() {
                if text.starts_with('/') {
                    self.handle_slash_command(&text);
                } else {
                    self.submit_message(text);
                }
                self.textarea = TextArea::default();
                self.autocomplete_matches.clear();
                self.autocomplete_selected = 0;
                self.arg_autocomplete_suggestions.clear();
                self.arg_autocomplete_selected = 0;
            }
            return;
        }

        self.textarea.input(key);
        self.update_autocomplete();
    }

    fn handle_slash_command(&mut self, input: &str) {
        let parts: Vec<&str> = input.splitn(2, ' ').collect();
        let cmd = parts[0];
        let arg = parts.get(1).map(|s| s.trim());

        match cmd {
            "/help" => {
                let mut help = String::from("Available commands:\n");
                for cmd in SLASH_COMMANDS {
                    let usage = cmd.usage.map(|u| format!(" {u}")).unwrap_or_default();
                    help.push_str(&format!("  {}{:<10} {}\n", cmd.name, usage, cmd.description));
                }
                self.messages.push(DisplayMessage {
                    role: MessageRole::System,
                    content: help.trim_end().to_string(),
                });
            }
            "/clear" => {
                self.api_messages.clear();
                self.messages.clear();
                self.messages.push(DisplayMessage {
                    role: MessageRole::System,
                    content: "Conversation cleared.".into(),
                });
                self.conversation = None;
                self.input_tokens = 0;
                self.output_tokens = 0;
            }
            "/save" => {
                self.save_conversation();
            }
            "/sessions" => {
                match SessionManager::list() {
                    Ok(entries) => {
                        if entries.is_empty() {
                            self.messages.push(DisplayMessage {
                                role: MessageRole::System,
                                content: "No saved sessions.".into(),
                            });
                        } else {
                            let list: Vec<String> = entries.iter().map(|e| e.to_string()).collect();
                            self.messages.push(DisplayMessage {
                                role: MessageRole::System,
                                content: format!("Saved sessions:\n{}", list.join("\n")),
                            });
                        }
                    }
                    Err(e) => {
                        self.messages.push(DisplayMessage {
                            role: MessageRole::System,
                            content: format!("Error listing sessions: {e}"),
                        });
                    }
                }
            }
            "/load" => {
                if let Some(id) = arg {
                    match SessionManager::resume(id) {
                        Ok(conv) => {
                            self.api_messages.clear();
                            self.messages.clear();
                            self.messages.push(DisplayMessage {
                                role: MessageRole::System,
                                content: format!("Loaded session: {}", conv.title.as_deref().unwrap_or("(untitled)")),
                            });
                            self.restore_conversation(conv);
                        }
                        Err(e) => {
                            self.messages.push(DisplayMessage {
                                role: MessageRole::System,
                                content: format!("Error loading session: {e}"),
                            });
                        }
                    }
                } else {
                    self.messages.push(DisplayMessage {
                        role: MessageRole::System,
                        content: "Usage: /load <session-id>".into(),
                    });
                }
            }
            "/model" => {
                if let Some(name) = arg {
                    if let Some(provider) = &mut self.provider {
                        if let Some(p) = Arc::get_mut(provider) {
                            p.set_model(name.to_string());
                            self.messages.push(DisplayMessage {
                                role: MessageRole::System,
                                content: format!("Model switched to: {name}"),
                            });
                        } else {
                            self.messages.push(DisplayMessage {
                                role: MessageRole::System,
                                content: "Cannot switch model while streaming.".into(),
                            });
                        }
                    } else {
                        self.messages.push(DisplayMessage {
                            role: MessageRole::System,
                            content: "No provider configured.".into(),
                        });
                    }
                } else {
                    let models_list = self.provider.as_ref()
                        .map(|p| {
                            let models: Vec<&str> = p.available_models().to_vec();
                            format!("\nAvailable models: {}", models.join(", "))
                        })
                        .unwrap_or_default();
                    self.messages.push(DisplayMessage {
                        role: MessageRole::System,
                        content: format!("Current model: {} (provider: {}){models_list}", self.model_name(), self.active_provider_name),
                    });
                }
            }
            "/compact" => {
                // Remove tool result blocks to save context
                let before = self.api_messages.len();
                self.api_messages.retain(|msg| {
                    !msg.content.iter().all(|b| matches!(b, ContentBlock::ToolResult { .. }))
                });
                let removed = before - self.api_messages.len();
                self.messages.push(DisplayMessage {
                    role: MessageRole::System,
                    content: format!("Compacted: removed {removed} tool result messages."),
                });
            }
            "/cost" => {
                let est_cost = estimate_cost(&self.active_provider_name, self.input_tokens, self.output_tokens);
                self.messages.push(DisplayMessage {
                    role: MessageRole::System,
                    content: format!(
                        "Token usage:\n  Input:  {}\n  Output: {}\n  Est. cost: ${:.4}",
                        self.input_tokens, self.output_tokens, est_cost
                    ),
                });
            }
            _ => {
                self.messages.push(DisplayMessage {
                    role: MessageRole::System,
                    content: format!("Unknown command: {cmd}. Type /help for available commands."),
                });
            }
        }
        self.auto_scroll = true;
    }

    fn submit_message(&mut self, text: String) {
        self.messages.push(DisplayMessage {
            role: MessageRole::User,
            content: text.clone(),
        });
        self.auto_scroll = true;
        self.api_messages.push(api_types::Message::user(&text));

        if self.provider.is_some() {
            self.start_streaming();
        } else {
            let echo = format!("Echo: {text}");
            self.messages.push(DisplayMessage {
                role: MessageRole::Assistant,
                content: echo.clone(),
            });
            self.api_messages.push(api_types::Message::assistant(&echo));
        }
    }

    fn start_streaming(&mut self) {
        let provider = match &self.provider {
            Some(p) => Arc::clone(p),
            None => return,
        };

        self.is_streaming = true;
        self.messages.push(DisplayMessage {
            role: MessageRole::Assistant,
            content: String::new(),
        });

        let messages = self.api_messages.clone();
        let system = self.system_prompt.clone();
        let tools = self.tool_definitions.clone();
        let event_tx = self.event_tx.clone();

        tokio::spawn(async move {
            let result = provider
                .stream(&messages, system.as_deref(), &tools, event_tx.clone())
                .await;
            match result {
                Ok(api_msg) => {
                    let _ = event_tx.send(Event::StreamComplete(api_msg));
                }
                Err(e) => {
                    let _ = event_tx.send(Event::StreamError(e.to_string()));
                }
            }
        });
    }

    fn process_next_tool_call(&mut self) {
        if self.pending_tool_index >= self.pending_tool_calls.len() {
            return;
        }

        let call = &self.pending_tool_calls[self.pending_tool_index];
        let needs_confirm = self
            .tool_registry
            .as_ref()
            .map(|r| r.requires_confirmation(&call.name))
            .unwrap_or(false);

        if needs_confirm && !self.always_allowed_tools.contains(&call.name) {
            let input_display = serde_json::to_string_pretty(&call.input).unwrap_or_default();
            self.confirm_dialog = Some(ConfirmDialog::new(call.name.clone(), input_display));
        } else {
            self.execute_current_tool_call();
        }
    }

    fn execute_current_tool_call(&mut self) {
        let call = match self.pending_tool_calls.get(self.pending_tool_index) {
            Some(c) => c,
            None => return,
        };

        let tool_use_id = call.id.clone();
        let tool_name = call.name.clone();
        let tool_input = call.input.clone();
        let registry = match &self.tool_registry {
            Some(r) => Arc::clone(r),
            None => return,
        };
        let event_tx = self.event_tx.clone();

        self.messages.push(DisplayMessage {
            role: MessageRole::System,
            content: format!("⚙ Executing {tool_name}..."),
        });
        self.auto_scroll = true;

        tokio::spawn(async move {
            let result = registry.execute(&tool_name, &tool_input).await;
            match result {
                Ok(output) => {
                    let _ = event_tx.send(Event::ToolResult {
                        tool_use_id,
                        content: output.content,
                        is_error: output.is_error,
                    });
                }
                Err(e) => {
                    let _ = event_tx.send(Event::ToolResult {
                        tool_use_id,
                        content: format!("Error: {e}"),
                        is_error: true,
                    });
                }
            }
        });
    }

    fn deny_current_tool_call(&mut self) {
        if let Some(call) = self.pending_tool_calls.get(self.pending_tool_index) {
            let tool_use_id = call.id.clone();
            self.handle_tool_result(tool_use_id, "Tool execution denied by user.".into(), true);
        }
    }

    fn handle_tool_result(&mut self, tool_use_id: String, content: String, is_error: bool) {
        let display_content = if content.len() > 500 {
            format!("{}...\n(truncated)", &content[..500])
        } else {
            content.clone()
        };

        self.messages.push(DisplayMessage {
            role: MessageRole::System,
            content: format!(
                "Tool result{}:\n{display_content}",
                if is_error { " (error)" } else { "" }
            ),
        });
        self.auto_scroll = true;

        self.pending_tool_index += 1;

        // Add tool result to API messages
        let result_msg = api_types::Message {
            role: "user".into(),
            content: vec![ContentBlock::ToolResult {
                tool_use_id,
                content,
                is_error: if is_error { Some(true) } else { None },
            }],
        };
        self.api_messages.push(result_msg);

        if self.pending_tool_index >= self.pending_tool_calls.len() {
            // All tool calls done, continue the agentic loop
            self.pending_tool_calls.clear();
            self.pending_tool_index = 0;
            self.start_streaming();
        } else {
            self.process_next_tool_call();
        }
    }

    fn save_conversation(&mut self) {
        let model_name = self.model_name().to_string();

        let conv = self.conversation.get_or_insert_with(|| {
            SavedConversation::new("unknown", "unknown")
        });
        conv.messages = self.api_messages.clone();
        conv.system_prompt = self.system_prompt.clone();
        conv.input_tokens = self.input_tokens;
        conv.output_tokens = self.output_tokens;
        conv.provider = self.active_provider_name.clone();
        conv.model = model_name;
        conv.updated_at = chrono::Utc::now();
        conv.auto_title();

        match conv.save() {
            Ok(path) => {
                self.messages.push(DisplayMessage {
                    role: MessageRole::System,
                    content: format!("Saved to {}", path.display()),
                });
            }
            Err(e) => {
                self.messages.push(DisplayMessage {
                    role: MessageRole::System,
                    content: format!("Failed to save: {e}"),
                });
            }
        }
        self.auto_scroll = true;
    }

    fn auto_save(&mut self) {
        // Only auto-save if we already have a conversation
        if self.conversation.is_some() {
            self.save_conversation();
            // Remove the save notification for auto-saves
            if let Some(msg) = self.messages.last() {
                if msg.content.starts_with("Saved to ") {
                    self.messages.pop();
                }
            }
        }
    }
}

fn estimate_cost(provider: &str, input_tokens: u64, output_tokens: u64) -> f64 {
    let (input_rate, output_rate) = match provider {
        "anthropic" => (3.0 / 1_000_000.0, 15.0 / 1_000_000.0),  // Sonnet pricing
        "openai" => (2.5 / 1_000_000.0, 10.0 / 1_000_000.0),     // GPT-4o pricing
        _ => (0.0, 0.0),
    };
    input_tokens as f64 * input_rate + output_tokens as f64 * output_rate
}
