# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project Overview

ericcode is a TUI (terminal UI) CLI application written in Rust that provides an interactive chat interface for multi-model AI conversations with integrated file operations, code search, and bash execution. Think "Claude Code clone" — it streams LLM responses, executes tools with user confirmation, persists sessions, and renders markdown in the terminal.

## Build & Development Commands

```bash
cargo build              # Debug build
cargo build --release    # Release build
cargo run                # Run the app
cargo check              # Fast type checking (no codegen)
cargo test               # Run tests
cargo clippy             # Lint
```

Rust edition: 2024.

## Architecture

### Core Loop (`app.rs`)

`App` is the central state machine. It holds both display messages (`DisplayMessage`) and API-format messages (`api::types::Message`) in parallel — UI rendering reads the former, API calls use the latter. The main event loop in `tui.rs` dispatches keyboard/mouse/resize events plus async channel messages (streaming deltas, tool results) into `App` methods.

### LLM Providers (`src/api/`)

The `LlmProvider` trait abstracts over Anthropic and OpenAI. Both implement streaming via SSE (`sse.rs` parses the event stream). Responses arrive as text deltas and tool-use blocks through an `mpsc` channel back to the app.

### Tool System (`src/tools/`)

The `Tool` trait + `ToolRegistry` pattern. Each tool (read_file, write_file, edit_file, bash, glob, grep) implements `execute()` and `requires_confirmation()`. Tools that modify state (bash, write, edit) trigger a confirmation dialog before execution.

### UI Layer (`src/ui/`)

Built on `ratatui` + `crossterm`. Layout is three zones: status bar (top), message list (middle), input box (bottom). Markdown rendering (`markdown.rs`) converts parsed markdown to styled `ratatui` spans with `syntect` syntax highlighting for code blocks. Input box includes slash command autocomplete with ghost text and a suggestions popup.

### Configuration (`config.rs`)

Loaded from `~/.config/ericcode/config.toml`. Environment variables (`ANTHROPIC_API_KEY`, `ANTHROPIC_MODEL`, `OPENAI_API_KEY`, `OPENAI_MODEL`) override file values.

### Session Persistence (`conversation.rs`, `session.rs`)

Conversations are saved as JSON in `~/.local/share/ericcode/conversations/`. `SessionManager` handles listing and resuming past sessions.

### Project Context (`project_context.rs`)

Walks the directory tree upward collecting `ERICCODE.md` files and injects their concatenated content into the system prompt.

## Key Patterns

- **Error handling:** `anyhow::Result<T>` throughout; custom `AppError` enum in `error.rs`.
- **Async:** Tokio runtime with full features. Streaming and tool execution are async; UI event loop is synchronous with channel-based message passing.
- **Dual message storage:** Display messages and API messages are maintained in parallel — mutations must update both.
- **Slash commands:** `/help`, `/clear`, `/save`, `/sessions`, `/load`, `/model`, `/compact`, `/cost`. Autocomplete matching is in `app.rs`.
