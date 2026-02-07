use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::app::App;

pub fn draw(f: &mut Frame, app: &App, area: Rect) {
    let model_name = app.model_name();
    let msg_count = app.messages.len();

    let mut spans = vec![
        Span::styled(" ericcode ", Style::default().bg(Color::Blue).fg(Color::White).add_modifier(Modifier::BOLD)),
        Span::raw(" "),
        Span::styled(model_name, Style::default().fg(Color::Cyan)),
        Span::raw(" │ "),
        Span::styled(format!("{msg_count} messages"), Style::default().fg(Color::DarkGray)),
    ];

    if app.is_streaming {
        spans.push(Span::raw(" │ "));
        let spinner = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
        let idx = (app.tick_count / 2) % spinner.len();
        spans.push(Span::styled(
            format!("{} streaming…", spinner[idx]),
            Style::default().fg(Color::Yellow),
        ));
    }

    if app.input_tokens > 0 || app.output_tokens > 0 {
        spans.push(Span::raw(" │ "));
        spans.push(Span::styled(
            format!("↑{} ↓{}", app.input_tokens, app.output_tokens),
            Style::default().fg(Color::DarkGray),
        ));
    }

    let bar = Paragraph::new(Line::from(spans))
        .style(Style::default().bg(Color::Rgb(30, 30, 30)));
    f.render_widget(bar, area);
}
