/// Minimal SSE line parser.
///
/// Feed lines from the byte stream; when a complete event is assembled
/// `feed_line` returns `Some((event_type, data))`.
#[derive(Debug, Default)]
pub struct SseParser {
    event_type: Option<String>,
    data_buf: String,
}

impl SseParser {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed a single line (without trailing newline).
    /// Returns `Some((event, data))` when a blank line (event boundary) is hit
    /// and there is accumulated data.
    pub fn feed_line(&mut self, line: &str) -> Option<(String, String)> {
        if line.is_empty() {
            // Blank line = event boundary
            if self.data_buf.is_empty() {
                return None;
            }
            let event = self.event_type.take().unwrap_or_else(|| "message".into());
            let data = std::mem::take(&mut self.data_buf);
            // Trim trailing newline from data
            let data = data.trim_end_matches('\n').to_string();
            return Some((event, data));
        }

        if let Some(rest) = line.strip_prefix("event:") {
            self.event_type = Some(rest.trim().to_string());
        } else if let Some(rest) = line.strip_prefix("data:") {
            if !self.data_buf.is_empty() {
                self.data_buf.push('\n');
            }
            self.data_buf.push_str(rest.trim_start());
        }
        // Ignore comments (lines starting with ':') and unknown fields

        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_basic_event() {
        let mut parser = SseParser::new();
        assert!(parser.feed_line("event: message_start").is_none());
        assert!(parser.feed_line("data: {\"type\":\"message_start\"}").is_none());
        let result = parser.feed_line("");
        assert!(result.is_some());
        let (event, data) = result.unwrap();
        assert_eq!(event, "message_start");
        assert_eq!(data, "{\"type\":\"message_start\"}");
    }

    #[test]
    fn test_default_event_type() {
        let mut parser = SseParser::new();
        assert!(parser.feed_line("data: hello").is_none());
        let (event, data) = parser.feed_line("").unwrap();
        assert_eq!(event, "message");
        assert_eq!(data, "hello");
    }

    #[test]
    fn test_multiline_data() {
        let mut parser = SseParser::new();
        parser.feed_line("data: line1");
        parser.feed_line("data: line2");
        let (_, data) = parser.feed_line("").unwrap();
        assert_eq!(data, "line1\nline2");
    }
}
