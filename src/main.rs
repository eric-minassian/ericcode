mod api;
mod app;
mod config;
mod conversation;
mod error;
mod project_context;
mod session;
mod tools;
mod tui;
mod ui;

use std::sync::Arc;

use clap::Parser;

use api::anthropic::AnthropicProvider;
use api::openai::OpenAiProvider;
use app::App;
use config::Config;
use session::SessionManager;
use tools::ToolRegistry;

#[derive(Parser)]
#[command(name = "ericcode", version, about = "A Claude Code-like CLI tool")]
struct Cli {
    /// Resume a previous session by ID
    #[arg(long)]
    resume: Option<String>,

    /// Override the active provider (anthropic, openai)
    #[arg(long)]
    provider: Option<String>,

    /// Override the model name
    #[arg(long)]
    model: Option<String>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let mut config = Config::load()?;

    // CLI overrides
    if let Some(provider) = &cli.provider {
        config.active = provider.clone();
    }
    if let Some(model) = &cli.model {
        match config.active.as_str() {
            "anthropic" => config.anthropic.model = model.clone(),
            "openai" => config.openai.model = model.clone(),
            _ => {}
        }
    }

    let mut tui = tui::Tui::new()?;
    tui.enter()?;
    tui.start_event_loop();

    let event_tx = tui.event_tx();
    let mut app = App::new(event_tx);

    // Set up tool registry
    let registry = Arc::new(ToolRegistry::new());
    app.tool_definitions = registry.definitions();
    app.tool_registry = Some(registry);
    app.active_provider_name = config.active.clone();

    // Set up provider
    match config.active.as_str() {
        "anthropic" => {
            if let Some(api_key) = config.active_api_key() {
                let provider = AnthropicProvider::new(
                    api_key,
                    Some(config.anthropic.model.clone()),
                    config.anthropic.base_url.clone(),
                );
                app.provider = Some(Arc::new(provider));
            }
        }
        "openai" => {
            if let Some(api_key) = config.active_api_key() {
                let provider = OpenAiProvider::new(
                    api_key,
                    Some(config.openai.model.clone()),
                    config.openai.base_url.clone(),
                );
                app.provider = Some(Arc::new(provider));
            }
        }
        _ => {}
    }

    // Load project context (ERICCODE.md)
    if let Ok(cwd) = std::env::current_dir() {
        if let Some(context) = project_context::load_project_context(&cwd) {
            let base_prompt = app.system_prompt.clone().unwrap_or_default();
            app.system_prompt = Some(format!("{base_prompt}\n\n# Project Context\n\n{context}"));
        }
    }

    // Resume session if requested
    if let Some(session_id) = &cli.resume {
        match SessionManager::resume(session_id) {
            Ok(conv) => {
                app.messages.push(app::DisplayMessage {
                    role: app::MessageRole::System,
                    content: format!(
                        "Resumed session: {}",
                        conv.title.as_deref().unwrap_or("(untitled)")
                    ),
                });
                app.restore_conversation(conv);
            }
            Err(e) => {
                app.messages.push(app::DisplayMessage {
                    role: app::MessageRole::System,
                    content: format!("Failed to resume session: {e}"),
                });
            }
        }
    }

    // Main event loop
    loop {
        tui.terminal.draw(|f| {
            ui::draw(f, &mut app);
        })?;

        if let Some(event) = tui.event_rx.recv().await {
            app.handle_event(event);
        }

        if app.should_quit {
            break;
        }
    }

    tui.exit()?;
    Ok(())
}
