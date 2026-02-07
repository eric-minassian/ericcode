use anyhow::Result;
use async_trait::async_trait;
use serde_json::json;

use super::{Tool, ToolOutput};

pub struct GrepTool;

#[async_trait]
impl Tool for GrepTool {
    fn name(&self) -> &str {
        "grep"
    }

    fn description(&self) -> &str {
        "Search for a regex pattern in files. Respects .gitignore rules. \
         Can search in a specific path or the current directory. \
         Returns matching file paths by default, or matching lines with content mode."
    }

    fn input_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "pattern": {
                    "type": "string",
                    "description": "The regex pattern to search for"
                },
                "path": {
                    "type": "string",
                    "description": "File or directory to search in (defaults to current directory)"
                },
                "glob": {
                    "type": "string",
                    "description": "Glob pattern to filter files (e.g. '*.rs', '*.{ts,tsx}')"
                },
                "include_content": {
                    "type": "boolean",
                    "description": "If true, show matching lines with line numbers (default false)"
                },
                "case_insensitive": {
                    "type": "boolean",
                    "description": "Case insensitive search (default false)"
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

        let glob_filter = input.get("glob").and_then(|v| v.as_str());

        let include_content = input
            .get("include_content")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        let case_insensitive = input
            .get("case_insensitive")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        // Compile regex
        let re = match regex::RegexBuilder::new(pattern)
            .case_insensitive(case_insensitive)
            .build()
        {
            Ok(r) => r,
            Err(e) => return Ok(ToolOutput::error(format!("Invalid regex: {e}"))),
        };

        // Optional glob filter
        let glob_matcher = if let Some(glob_pat) = glob_filter {
            match globset::GlobBuilder::new(glob_pat).build() {
                Ok(g) => Some(globset::GlobSet::builder().add(g).build()?),
                Err(e) => return Ok(ToolOutput::error(format!("Invalid glob: {e}"))),
            }
        } else {
            None
        };

        let walker = ignore::WalkBuilder::new(search_path)
            .hidden(false)
            .git_ignore(true)
            .git_global(true)
            .build();

        let mut results = Vec::new();
        let mut file_count = 0;
        let mut match_count = 0;

        for entry in walker {
            let entry = match entry {
                Ok(e) => e,
                Err(_) => continue,
            };

            let path = entry.path();
            if !path.is_file() {
                continue;
            }

            // Apply glob filter
            if let Some(matcher) = &glob_matcher {
                let filename = path.file_name().unwrap_or_default().to_string_lossy();
                if !matcher.is_match(filename.as_ref()) {
                    continue;
                }
            }

            // Read file (skip binary files)
            let content = match std::fs::read_to_string(path) {
                Ok(c) => c,
                Err(_) => continue,
            };

            let mut file_matches = Vec::new();
            for (line_num, line) in content.lines().enumerate() {
                if re.is_match(line) {
                    match_count += 1;
                    if include_content {
                        file_matches.push(format!("{}:{}: {}", path.display(), line_num + 1, line));
                    }
                }
            }

            if !file_matches.is_empty() || (!include_content && content.lines().any(|l| re.is_match(l))) {
                file_count += 1;
                if include_content {
                    results.extend(file_matches);
                } else {
                    results.push(path.display().to_string());
                }
            }

            // Limit results
            if results.len() > 1000 {
                results.push("... (results truncated)".to_string());
                break;
            }
        }

        if results.is_empty() {
            return Ok(ToolOutput::success("No matches found."));
        }

        let output = results.join("\n");
        Ok(ToolOutput::success(format!(
            "{output}\n\n({match_count} matches in {file_count} files)"
        )))
    }
}
