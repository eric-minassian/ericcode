pub mod anthropic;
pub mod openai;
pub mod sse;
pub mod types;

use anyhow::Result;
use tokio::sync::mpsc;

use types::*;
use crate::tui::Event;

#[async_trait::async_trait]
pub trait LlmProvider: Send + Sync {
    fn model_name(&self) -> &str;
    fn set_model(&mut self, model: String);
    fn available_models(&self) -> &[&str];

    async fn stream(
        &self,
        messages: &[Message],
        system: Option<&str>,
        tools: &[ToolDefinition],
        event_tx: mpsc::UnboundedSender<Event>,
    ) -> Result<Message>;
}
