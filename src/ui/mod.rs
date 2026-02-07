pub mod confirm_dialog;
pub mod input_box;
pub mod markdown;
pub mod message_list;
pub mod status_bar;

use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout},
};

use crate::app::App;

pub fn draw(f: &mut Frame, app: &mut App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),        // status bar / header
            Constraint::Min(5),           // messages
            Constraint::Length(3),         // input
        ])
        .split(f.area());

    status_bar::draw(f, app, chunks[0]);
    message_list::draw(f, app, chunks[1]);
    input_box::draw(f, app, chunks[2]);

    // Draw confirm dialog overlay if present
    if let Some(dialog) = &app.confirm_dialog {
        confirm_dialog::draw(f, dialog);
    }
}
