use anyhow::Result;

use crate::conversation::SavedConversation;

pub struct SessionManager;

impl SessionManager {
    pub fn list() -> Result<Vec<SessionEntry>> {
        let dir = match SavedConversation::data_dir() {
            Some(d) => d,
            None => return Ok(Vec::new()),
        };

        if !dir.exists() {
            return Ok(Vec::new());
        }

        let mut entries = Vec::new();
        for entry in std::fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("json") {
                let contents = match std::fs::read_to_string(&path) {
                    Ok(c) => c,
                    Err(_) => continue,
                };
                let conv: SavedConversation = match serde_json::from_str(&contents) {
                    Ok(c) => c,
                    Err(_) => continue,
                };
                entries.push(SessionEntry {
                    id: conv.id,
                    title: conv.title.unwrap_or_else(|| "(untitled)".into()),
                    updated_at: conv.updated_at.to_string(),
                    message_count: conv.messages.len(),
                    model: conv.model,
                });
            }
        }

        // Sort by updated_at descending
        entries.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        Ok(entries)
    }

    pub fn resume(id: &str) -> Result<SavedConversation> {
        SavedConversation::load(id)
    }
}

pub struct SessionEntry {
    pub id: String,
    pub title: String,
    pub updated_at: String,
    pub message_count: usize,
    pub model: String,
}

impl std::fmt::Display for SessionEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "[{}] {} ({} msgs, {}) - {}",
            &self.id[..8],
            self.title,
            self.message_count,
            self.model,
            self.updated_at,
        )
    }
}
