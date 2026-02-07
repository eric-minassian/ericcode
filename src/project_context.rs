use std::path::Path;

/// Load ERICCODE.md files by walking from `start_dir` up to filesystem root.
/// Returns concatenated content of all found files (closest first).
pub fn load_project_context(start_dir: &Path) -> Option<String> {
    let mut contexts = Vec::new();
    let mut dir = start_dir.to_path_buf();

    loop {
        let candidate = dir.join("ERICCODE.md");
        if candidate.is_file() {
            if let Ok(content) = std::fs::read_to_string(&candidate) {
                contexts.push((candidate.clone(), content));
            }
        }

        if !dir.pop() {
            break;
        }
    }

    if contexts.is_empty() {
        return None;
    }

    // Reverse so root-level comes first, closest comes last (overrides)
    contexts.reverse();

    let mut result = String::new();
    for (path, content) in &contexts {
        result.push_str(&format!("# From {}\n\n", path.display()));
        result.push_str(content);
        result.push_str("\n\n");
    }

    Some(result)
}
