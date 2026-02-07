use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph},
};

use crate::app::{App, SLASH_COMMANDS};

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

    // Ghost text: show the rest of the top completion inline
    let input = app.current_input();
    if !app.autocomplete_matches.is_empty() && input.starts_with('/') {
        let idx = app.autocomplete_matches[app.autocomplete_selected];
        let cmd = &SLASH_COMMANDS[idx];
        if cmd.name.len() > input.len() {
            let ghost = &cmd.name[input.len()..];
            // Position ghost text right after current input (inside the block, offset by border+title)
            let input_col = area.x + 1 + input.len() as u16; // +1 for left border
            let input_row = area.y + 1; // +1 for top border
            if input_col < area.x + area.width {
                let available = (area.x + area.width - input_col) as usize;
                let ghost_text = if ghost.len() > available {
                    &ghost[..available]
                } else {
                    ghost
                };
                let ghost_span = Span::styled(ghost_text, Style::default().fg(Color::DarkGray));
                let ghost_line = Line::from(ghost_span);
                let ghost_area = Rect::new(input_col, input_row, ghost_text.len() as u16, 1);
                f.render_widget(Paragraph::new(ghost_line), ghost_area);
            }
        }
    } else if !app.arg_autocomplete_suggestions.is_empty() && input.starts_with("/model ") {
        // Ghost text for model argument autocomplete
        let model = &app.arg_autocomplete_suggestions[app.arg_autocomplete_selected];
        let arg = &input["/model ".len()..];
        if model.len() > arg.len() {
            let ghost = &model[arg.len()..];
            let input_col = area.x + 1 + input.len() as u16;
            let input_row = area.y + 1;
            if input_col < area.x + area.width {
                let available = (area.x + area.width - input_col) as usize;
                let ghost_text = if ghost.len() > available {
                    &ghost[..available]
                } else {
                    ghost
                };
                let ghost_span = Span::styled(ghost_text, Style::default().fg(Color::DarkGray));
                let ghost_line = Line::from(ghost_span);
                let ghost_area = Rect::new(input_col, input_row, ghost_text.len() as u16, 1);
                f.render_widget(Paragraph::new(ghost_line), ghost_area);
            }
        }
    }

    // Autocomplete suggestions popup (rendered above the input box)
    if !app.autocomplete_matches.is_empty() {
        draw_autocomplete_popup(f, app, area);
    } else if !app.arg_autocomplete_suggestions.is_empty() {
        draw_model_autocomplete_popup(f, app, area);
    }
}

fn draw_autocomplete_popup(f: &mut Frame, app: &App, input_area: Rect) {
    let matches = &app.autocomplete_matches;
    let num_items = matches.len().min(8); // Show at most 8 suggestions
    let popup_height = num_items as u16 + 2; // +2 for borders

    // Find the widest line to size the popup
    let mut max_width: u16 = 20;
    for &idx in matches.iter().take(8) {
        let cmd = &SLASH_COMMANDS[idx];
        let line_len = cmd.name.len() + 3 + cmd.description.len(); // "  /cmd  description"
        max_width = max_width.max(line_len as u16 + 4);
    }
    max_width = max_width.min(input_area.width.saturating_sub(2));

    // Position above the input area
    let popup_y = input_area.y.saturating_sub(popup_height);
    let popup_x = input_area.x + 1;
    let popup_area = Rect::new(popup_x, popup_y, max_width, popup_height);

    // Build lines
    let mut lines: Vec<Line<'_>> = Vec::new();
    for (i, &cmd_idx) in matches.iter().take(8).enumerate() {
        let cmd = &SLASH_COMMANDS[cmd_idx];
        let is_selected = i == app.autocomplete_selected;

        let name_style = if is_selected {
            Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::White)
        };
        let desc_style = if is_selected {
            Style::default().fg(Color::Gray)
        } else {
            Style::default().fg(Color::DarkGray)
        };
        let marker = if is_selected { "> " } else { "  " };
        let marker_style = Style::default().fg(Color::Green);

        let mut spans = vec![
            Span::styled(marker, marker_style),
            Span::styled(cmd.name, name_style),
        ];
        if let Some(usage) = cmd.usage {
            spans.push(Span::styled(format!(" {usage}"), Style::default().fg(Color::DarkGray)));
        }
        spans.push(Span::styled(
            format!("  {}", cmd.description),
            desc_style,
        ));
        lines.push(Line::from(spans));
    }

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::DarkGray))
        .title(" Commands ")
        .title_style(Style::default().fg(Color::DarkGray));

    let popup = Paragraph::new(lines).block(block);

    f.render_widget(Clear, popup_area);
    f.render_widget(popup, popup_area);
}

fn draw_model_autocomplete_popup(f: &mut Frame, app: &App, input_area: Rect) {
    let suggestions = &app.arg_autocomplete_suggestions;
    let num_items = suggestions.len().min(8);
    let popup_height = num_items as u16 + 2; // +2 for borders

    let mut max_width: u16 = 20;
    for model in suggestions.iter().take(8) {
        let line_len = model.len() + 4; // "  " marker + model + padding
        max_width = max_width.max(line_len as u16 + 4);
    }
    max_width = max_width.min(input_area.width.saturating_sub(2));

    let popup_y = input_area.y.saturating_sub(popup_height);
    let popup_x = input_area.x + 1;
    let popup_area = Rect::new(popup_x, popup_y, max_width, popup_height);

    let mut lines: Vec<Line<'_>> = Vec::new();
    for (i, model) in suggestions.iter().take(8).enumerate() {
        let is_selected = i == app.arg_autocomplete_selected;

        let name_style = if is_selected {
            Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::White)
        };
        let marker = if is_selected { "> " } else { "  " };
        let marker_style = Style::default().fg(Color::Green);

        lines.push(Line::from(vec![
            Span::styled(marker, marker_style),
            Span::styled(model.as_str(), name_style),
        ]));
    }

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::DarkGray))
        .title(" Models ")
        .title_style(Style::default().fg(Color::DarkGray));

    let popup = Paragraph::new(lines).block(block);

    f.render_widget(Clear, popup_area);
    f.render_widget(popup, popup_area);
}
