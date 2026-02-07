use pulldown_cmark::{Event as MdEvent, Options, Parser, Tag, TagEnd, CodeBlockKind};
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use syntect::{
    easy::HighlightLines,
    highlighting::{ThemeSet, Style as SyntectStyle},
    parsing::SyntaxSet,
    util::LinesWithEndings,
};

pub struct MarkdownRenderer {
    syntax_set: SyntaxSet,
    theme_set: ThemeSet,
}

impl MarkdownRenderer {
    pub fn new() -> Self {
        Self {
            syntax_set: SyntaxSet::load_defaults_newlines(),
            theme_set: ThemeSet::load_defaults(),
        }
    }

    pub fn render(&self, text: &str, width: usize) -> Vec<Line<'static>> {
        let mut lines: Vec<Line<'static>> = Vec::new();
        let mut opts = Options::empty();
        opts.insert(Options::ENABLE_STRIKETHROUGH);
        opts.insert(Options::ENABLE_TABLES);

        let parser = Parser::new_ext(text, opts);

        let mut in_code_block = false;
        let mut code_lang = String::new();
        let mut code_buf = String::new();
        let mut current_spans: Vec<Span<'static>> = Vec::new();
        let mut style_stack: Vec<Style> = vec![Style::default()];
        let mut _in_heading = false;
        let mut list_depth: usize = 0;
        let mut ordered_index: Option<u64> = None;

        for event in parser {
            match event {
                MdEvent::Start(tag) => match tag {
                    Tag::Heading { level, .. } => {
                        flush_spans(&mut current_spans, &mut lines);
                        _in_heading = true;
                        let color = match level {
                            pulldown_cmark::HeadingLevel::H1 => Color::Magenta,
                            pulldown_cmark::HeadingLevel::H2 => Color::Cyan,
                            _ => Color::Blue,
                        };
                        style_stack.push(
                            Style::default()
                                .fg(color)
                                .add_modifier(Modifier::BOLD),
                        );
                    }
                    Tag::CodeBlock(kind) => {
                        flush_spans(&mut current_spans, &mut lines);
                        in_code_block = true;
                        code_buf.clear();
                        code_lang = match kind {
                            CodeBlockKind::Fenced(lang) => lang.to_string(),
                            _ => String::new(),
                        };
                    }
                    Tag::Emphasis => {
                        let base = current_style(&style_stack);
                        style_stack.push(base.add_modifier(Modifier::ITALIC));
                    }
                    Tag::Strong => {
                        let base = current_style(&style_stack);
                        style_stack.push(base.add_modifier(Modifier::BOLD));
                    }
                    Tag::Strikethrough => {
                        let base = current_style(&style_stack);
                        style_stack.push(base.add_modifier(Modifier::CROSSED_OUT));
                    }
                    Tag::List(start) => {
                        flush_spans(&mut current_spans, &mut lines);
                        list_depth += 1;
                        ordered_index = start;
                    }
                    Tag::Item => {
                        flush_spans(&mut current_spans, &mut lines);
                        let indent = "  ".repeat(list_depth.saturating_sub(1));
                        let bullet = if let Some(idx) = &mut ordered_index {
                            let b = format!("{indent}{idx}. ");
                            *idx += 1;
                            b
                        } else {
                            format!("{indent}• ")
                        };
                        current_spans.push(Span::styled(
                            bullet,
                            Style::default().fg(Color::DarkGray),
                        ));
                    }
                    Tag::Link { dest_url: _, .. } => {
                        let base = current_style(&style_stack);
                        style_stack.push(base.fg(Color::Blue).add_modifier(Modifier::UNDERLINED));
                    }
                    Tag::Paragraph => {}
                    _ => {}
                },

                MdEvent::End(tag_end) => match tag_end {
                    TagEnd::Heading(_) => {
                        flush_spans(&mut current_spans, &mut lines);
                        style_stack.pop();
                        _in_heading = false;
                        lines.push(Line::from(""));
                    }
                    TagEnd::CodeBlock => {
                        in_code_block = false;
                        let highlighted = self.highlight_code(&code_buf, &code_lang);
                        // Add code block border
                        lines.push(Line::from(Span::styled(
                            format!("┌─ {}", if code_lang.is_empty() { "code" } else { &code_lang }),
                            Style::default().fg(Color::DarkGray),
                        )));
                        lines.extend(highlighted);
                        lines.push(Line::from(Span::styled(
                            "└─",
                            Style::default().fg(Color::DarkGray),
                        )));
                        code_buf.clear();
                    }
                    TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough | TagEnd::Link => {
                        style_stack.pop();
                    }
                    TagEnd::List(_) => {
                        list_depth = list_depth.saturating_sub(1);
                        if list_depth == 0 {
                            ordered_index = None;
                        }
                    }
                    TagEnd::Item => {
                        flush_spans(&mut current_spans, &mut lines);
                    }
                    TagEnd::Paragraph => {
                        flush_spans(&mut current_spans, &mut lines);
                        lines.push(Line::from(""));
                    }
                    _ => {}
                },

                MdEvent::Text(text) => {
                    if in_code_block {
                        code_buf.push_str(&text);
                    } else {
                        let style = current_style(&style_stack);
                        // Word-wrap the text
                        let text_str = text.to_string();
                        current_spans.push(Span::styled(text_str, style));
                    }
                }

                MdEvent::Code(code) => {
                    current_spans.push(Span::styled(
                        format!("`{code}`"),
                        Style::default()
                            .fg(Color::Yellow)
                            .bg(Color::Rgb(40, 40, 40)),
                    ));
                }

                MdEvent::SoftBreak => {
                    current_spans.push(Span::raw(" "));
                }

                MdEvent::HardBreak => {
                    flush_spans(&mut current_spans, &mut lines);
                }

                MdEvent::Rule => {
                    flush_spans(&mut current_spans, &mut lines);
                    lines.push(Line::from(Span::styled(
                        "─".repeat(width.min(60)),
                        Style::default().fg(Color::DarkGray),
                    )));
                }

                _ => {}
            }
        }

        flush_spans(&mut current_spans, &mut lines);
        lines
    }

    fn highlight_code(&self, code: &str, lang: &str) -> Vec<Line<'static>> {
        let syntax = self
            .syntax_set
            .find_syntax_by_token(lang)
            .unwrap_or_else(|| self.syntax_set.find_syntax_plain_text());

        let theme = &self.theme_set.themes["base16-ocean.dark"];
        let mut highlighter = HighlightLines::new(syntax, theme);
        let mut lines = Vec::new();

        for line_str in LinesWithEndings::from(code) {
            let highlighted = match highlighter.highlight_line(line_str, &self.syntax_set) {
                Ok(h) => h,
                Err(_) => {
                    lines.push(Line::from(Span::raw(line_str.to_string())));
                    continue;
                }
            };

            let spans: Vec<Span<'static>> = highlighted
                .into_iter()
                .map(|(style, text)| {
                    let fg = syntect_to_ratatui_color(style);
                    Span::styled(
                        text.to_string(),
                        Style::default()
                            .fg(fg)
                            .bg(Color::Rgb(30, 30, 40)),
                    )
                })
                .collect();

            lines.push(Line::from(spans));
        }

        lines
    }
}

fn current_style(stack: &[Style]) -> Style {
    stack.last().copied().unwrap_or_default()
}

fn flush_spans(spans: &mut Vec<Span<'static>>, lines: &mut Vec<Line<'static>>) {
    if !spans.is_empty() {
        lines.push(Line::from(std::mem::take(spans)));
    }
}

fn syntect_to_ratatui_color(style: SyntectStyle) -> Color {
    Color::Rgb(style.foreground.r, style.foreground.g, style.foreground.b)
}
