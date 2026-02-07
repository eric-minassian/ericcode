use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Style},
    widgets::{Block, Borders},
};

use crate::app::App;

pub fn draw(f: &mut Frame, app: &mut App, area: Rect) {
    let block = Block::default()
        .borders(Borders::TOP)
        .border_style(Style::default().fg(Color::DarkGray))
        .title(" > ")
        .title_style(Style::default().fg(Color::Green));

    app.textarea.set_block(block);
    app.textarea.set_cursor_line_style(Style::default());
    app.textarea.set_cursor_style(Style::default().bg(Color::White).fg(Color::Black));
    app.textarea.set_placeholder_text("Type a message… (Ctrl+C to quit)");
    app.textarea.set_placeholder_style(Style::default().fg(Color::DarkGray));

    f.render_widget(&app.textarea, area);
}
