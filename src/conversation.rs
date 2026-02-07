use std::path::PathBuf;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::api::types::Message;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedConversation {
    pub id: String,
    pub title: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub model: String,
    pub provider: String,
    pub messages: Vec<Message>,
    pub system_prompt: Option<String>,
    pub input_tokens: u64,
    pub output_tokens: u64,
}

impl SavedConversation {
    pub fn new(provider: &str, model: &str) -> Self {
        let now = Utc::now();
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            title: None,
            created_at: now,
            updated_at: now,
            model: model.to_string(),
            provider: provider.to_string(),
            messages: Vec::new(),
            system_prompt: None,
            input_tokens: 0,
            output_tokens: 0,
        }
    }

    pub fn data_dir() -> Option<PathBuf> {
        dirs::data_dir().map(|d| d.join("ericcode").join("conversations"))
    }

    #[allow(dead_code)]
    pub fn file_path(&self) -> Option<PathBuf> {
        Self::data_dir().map(|d| d.join(format!("{}.json", self.id)))
    }

    pub fn save(&self) -> Result<PathBuf> {
        let dir = Self::data_dir().context("Could not determine data directory")?;
        std::fs::create_dir_all(&dir)?;

        let path = dir.join(format!("{}.json", self.id));
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(&path, json)?;
        Ok(path)
    }

    pub fn load(id: &str) -> Result<Self> {
        let dir = Self::data_dir().context("Could not determine data directory")?;
        let path = dir.join(format!("{id}.json"));
        let contents = std::fs::read_to_string(&path)
            .with_context(|| format!("Failed to read conversation {id}"))?;
        let conv: Self = serde_json::from_str(&contents)?;
        Ok(conv)
    }

    pub fn auto_title(&mut self) {
        if self.title.is_some() {
            return;
        }
        // Use first user message as title
        for msg in &self.messages {
            if msg.role == "user" {
                let text = msg.text_content();
                if !text.is_empty() {
                    let title = if text.len() > 60 {
                        format!("{}…", &text[..60])
                    } else {
                        text
                    };
                    self.title = Some(title);
                    return;
                }
            }
        }
    }
}
