use anyhow::Result;
use async_trait::async_trait;
use serde_json::json;

use super::{Tool, ToolOutput};

pub struct GlobTool;

#[async_trait]
impl Tool for GlobTool {
    fn name(&self) -> &str {
        "glob"
    }

    fn description(&self) -> &str {
        "Find files matching a glob pattern. Supports patterns like '**/*.rs', 'src/**/*.ts'. \
         Respects .gitignore rules. Returns matching file paths sorted by modification time."
    }

    fn input_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "pattern": {
                    "type": "string",
                    "description": "The glob pattern to match files against"
                },
                "path": {
                    "type": "string",
                    "description": "The directory to search in (defaults to current directory)"
                }
            },
            "required": ["pattern"]
        })
    }

    async fn execute(&self, input: &serde_json::Value) -> Result<ToolOutput> {
        let pattern = input
            .get("pattern")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow::anyhow!("pattern is required"))?;

        let search_path = input
            .get("path")
            .and_then(|v| v.as_str())
            .unwrap_or(".");

        // Use globset for pattern matching
        let glob = match globset::GlobBuilder::new(pattern)
            .literal_separator(false)
            .build()
        {
            Ok(g) => g,
            Err(e) => return Ok(ToolOutput::error(format!("Invalid glob pattern: {e}"))),
        };
        let matcher = globset::GlobSet::builder().add(glob).build()?;

        // Walk directory respecting .gitignore
        let walker = ignore::WalkBuilder::new(search_path)
            .hidden(false)
            .git_ignore(true)
            .git_global(true)
            .build();

        let mut matches: Vec<(String, std::time::SystemTime)> = Vec::new();

        for entry in walker {
            let entry = match entry {
                Ok(e) => e,
                Err(_) => continue,
            };

            let path = entry.path();
            if !path.is_file() {
                continue;
            }

            // Match against the relative path from search_path
            let rel_path = path
                .strip_prefix(search_path)
                .unwrap_or(path);

            if matcher.is_match(rel_path) {
                let mtime = path
                    .metadata()
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                matches.push((path.display().to_string(), mtime));
            }
        }

        // Sort by modification time (newest first)
        matches.sort_by(|a, b| b.1.cmp(&a.1));

        if matches.is_empty() {
            return Ok(ToolOutput::success("No files matched the pattern."));
        }

        let result: Vec<String> = matches.into_iter().map(|(p, _)| p).collect();
        let count = result.len();
        let output = result.join("\n");

        Ok(ToolOutput::success(format!("{output}\n\n({count} files)")))
    }
}
