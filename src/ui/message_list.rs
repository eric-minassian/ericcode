use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, Wrap},
};

use crate::app::{App, MessageRole};
use super::markdown::MarkdownRenderer;

pub fn draw(f: &mut Frame, app: &mut App, area: Rect) {
    let block = Block::default().borders(Borders::NONE);
    let inner = block.inner(area);
    let width = inner.width as usize;

    let renderer = MarkdownRenderer::new();

    let mut all_lines: Vec<Line<'_>> = Vec::new();

    for msg in &app.messages {
        let (role_label, role_style) = match msg.role {
            MessageRole::User => (
                "You",
                Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD),
            ),
            MessageRole::Assistant => (
                "Assistant",
                Style::default()
                    .fg(Color::Blue)
                    .add_modifier(Modifier::BOLD),
            ),
            MessageRole::System => (
                "System",
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
        };

        all_lines.push(Line::from(Span::styled(
            format!("─── {role_label} ───"),
            role_style,
        )));

        // Render markdown for assistant messages, plain text for others
        if msg.role == MessageRole::Assistant && !msg.content.is_empty() {
            let md_lines = renderer.render(&msg.content, width);
            all_lines.extend(md_lines);
        } else {
            // Simple word-wrapped text for user/system messages
            let wrapped = textwrap(&msg.content, width.saturating_sub(1).max(1));
            for line_text in wrapped {
                all_lines.push(Line::from(Span::raw(line_text)));
            }
        }

        all_lines.push(Line::from(""));
    }

    let total_lines = all_lines.len();
    let visible_height = inner.height as usize;

    if app.auto_scroll {
        app.scroll_offset = total_lines.saturating_sub(visible_height);
    }

    let max_scroll = total_lines.saturating_sub(visible_height);
    app.scroll_offset = app.scroll_offset.min(max_scroll);

    let visible_lines: Vec<Line<'_>> = all_lines
        .into_iter()
        .skip(app.scroll_offset)
        .take(visible_height)
        .collect();

    let paragraph = Paragraph::new(visible_lines)
        .block(block)
        .wrap(Wrap { trim: false });

    f.render_widget(paragraph, area);
}

fn textwrap(text: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return vec![text.to_string()];
    }

    let mut result = Vec::new();
    for line in text.split('\n') {
        if line.is_empty() {
            result.push(String::new());
            continue;
        }

        let mut current = String::new();
        for word in line.split_whitespace() {
            if current.is_empty() {
                current = word.to_string();
            } else if current.len() + 1 + word.len() <= width {
                current.push(' ');
                current.push_str(word);
            } else {
                result.push(current);
                current = word.to_string();
            }
        }
        if !current.is_empty() {
            result.push(current);
        }
    }

    if result.is_empty() {
        result.push(String::new());
    }

    result
}
