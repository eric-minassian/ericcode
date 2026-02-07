use std::time::Duration;

use crossterm::{
    event::{
        DisableMouseCapture, EnableMouseCapture, Event as CrosstermEvent, EventStream, KeyEvent,
        MouseEvent,
    },
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use futures::StreamExt;
use ratatui::backend::CrosstermBackend;
use tokio::sync::mpsc;

use crate::api::types::Message;

pub type Terminal = ratatui::Terminal<CrosstermBackend<std::io::Stdout>>;

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum Event {
    Key(KeyEvent),
    Mouse(MouseEvent),
    Resize(u16, u16),
    Tick,
    Render,
    /// Stream delta from LLM API
    StreamDelta(String),
    /// Stream completed with token counts
    StreamDone { input_tokens: u64, output_tokens: u64 },
    /// Complete API message for conversation history
    StreamComplete(Message),
    /// Stream error
    StreamError(String),
    /// Tool execution result
    ToolResult {
        tool_use_id: String,
        content: String,
        is_error: bool,
    },
    Quit,
}

pub struct Tui {
    pub terminal: Terminal,
    pub event_rx: mpsc::UnboundedReceiver<Event>,
    event_tx: mpsc::UnboundedSender<Event>,
    tick_rate: Duration,
    render_rate: Duration,
}

impl Tui {
    pub fn new() -> anyhow::Result<Self> {
        let backend = CrosstermBackend::new(std::io::stdout());
        let terminal = Terminal::new(backend)?;
        let (event_tx, event_rx) = mpsc::unbounded_channel();

        Ok(Self {
            terminal,
            event_rx,
            event_tx,
            tick_rate: Duration::from_millis(250),
            render_rate: Duration::from_millis(50),
        })
    }

    pub fn event_tx(&self) -> mpsc::UnboundedSender<Event> {
        self.event_tx.clone()
    }

    pub fn enter(&mut self) -> anyhow::Result<()> {
        enable_raw_mode()?;
        crossterm::execute!(
            std::io::stdout(),
            EnterAlternateScreen,
            EnableMouseCapture,
        )?;
        self.terminal.hide_cursor()?;
        self.terminal.clear()?;
        Ok(())
    }

    pub fn exit(&mut self) -> anyhow::Result<()> {
        disable_raw_mode()?;
        crossterm::execute!(
            std::io::stdout(),
            LeaveAlternateScreen,
            DisableMouseCapture,
        )?;
        self.terminal.show_cursor()?;
        Ok(())
    }

    pub fn start_event_loop(&self) {
        let tx = self.event_tx.clone();
        let tick_rate = self.tick_rate;
        let render_rate = self.render_rate;

        tokio::spawn(async move {
            let mut reader = EventStream::new();
            let mut tick_interval = tokio::time::interval(tick_rate);
            let mut render_interval = tokio::time::interval(render_rate);

            loop {
                let tick_delay = tick_interval.tick();
                let render_delay = render_interval.tick();
                let crossterm_event = reader.next();

                tokio::select! {
                    maybe_event = crossterm_event => {
                        match maybe_event {
                            Some(Ok(event)) => {
                                let app_event = match event {
                                    CrosstermEvent::Key(key) => Event::Key(key),
                                    CrosstermEvent::Mouse(mouse) => Event::Mouse(mouse),
                                    CrosstermEvent::Resize(w, h) => Event::Resize(w, h),
                                    _ => continue,
                                };
                                if tx.send(app_event).is_err() {
                                    break;
                                }
                            }
                            Some(Err(_)) => {
                                let _ = tx.send(Event::Quit);
                                break;
                            }
                            None => break,
                        }
                    }
                    _ = tick_delay => {
                        if tx.send(Event::Tick).is_err() {
                            break;
                        }
                    }
                    _ = render_delay => {
                        if tx.send(Event::Render).is_err() {
                            break;
                        }
                    }
                }
            }
        });
    }
}
