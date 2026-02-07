use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph, Wrap},
};

pub struct ConfirmDialog {
    pub tool_name: String,
    pub tool_input: String,
}

impl ConfirmDialog {
    pub fn new(tool_name: String, tool_input: String) -> Self {
        Self {
            tool_name,
            tool_input,
        }
    }
}

pub fn draw(f: &mut Frame, dialog: &ConfirmDialog) {
    let area = f.area();
    // Center the dialog
    let dialog_width = (area.width * 3 / 4).min(80);
    let dialog_height = (area.height * 2 / 3).min(20);
    let x = (area.width.saturating_sub(dialog_width)) / 2;
    let y = (area.height.saturating_sub(dialog_height)) / 2;

    let dialog_area = Rect::new(x, y, dialog_width, dialog_height);

    // Clear background
    f.render_widget(Clear, dialog_area);

    let block = Block::default()
        .title(format!(" Confirm: {} ", dialog.tool_name))
        .title_style(Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Yellow));

    let inner = block.inner(dialog_area);
    f.render_widget(block, dialog_area);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(1),     // content
            Constraint::Length(2),   // buttons
        ])
        .split(inner);

    // Show truncated input
    let input_display = if dialog.tool_input.len() > 500 {
        format!("{}...", &dialog.tool_input[..500])
    } else {
        dialog.tool_input.clone()
    };

    let content = Paragraph::new(input_display)
        .style(Style::default().fg(Color::White))
        .wrap(Wrap { trim: false });
    f.render_widget(content, chunks[0]);

    let buttons = Paragraph::new(Line::from(vec![
        Span::raw(" "),
        Span::styled("[Y]es", Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)),
        Span::raw("  "),
        Span::styled("[N]o", Style::default().fg(Color::Red).add_modifier(Modifier::BOLD)),
        Span::raw("  "),
        Span::styled("[A]lways allow this tool", Style::default().fg(Color::Cyan)),
    ]));
    f.render_widget(buttons, chunks[1]);
}
