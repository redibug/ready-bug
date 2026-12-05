//! Ready Bug — local model manager for Ollama and ComfyUI.
//!
//! Screens: Models (home) · Comfy (daemon + image/video models).
//! See DESIGN.md for where this is all going. The agent-first era
//! (v0–v0.4) lives on the `archive/agent-manager` branch.

mod cli;
use ready_bug::{comfy, ollama};

use crossterm::event::{
    self, Event, KeyCode, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use crossterm::execute;
use ollama::ModelInfo;
use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph},
    Frame,
};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

const PINK: Color = Color::Rgb(255, 121, 198);
const DIM: Color = Color::Rgb(140, 140, 160);

#[derive(PartialEq, Clone, Copy)]
enum Screen {
    Models,
    Media,
}

enum MediaEvent {
    Gathered(Box<comfy::ComfyStatus>),
    /// One line of live output from a running comfy action.
    LogLine(String),
    ActionDone {
        label: String,
        result: Result<String, String>,
    },
}

enum ModelsStatus {
    Loading,
    Ok(Vec<ModelInfo>),
    Err(String),
}

struct App {
    screen: Screen,
    models: ModelsStatus,
    models_rx: Receiver<Result<Vec<ModelInfo>, String>>,
    models_tx: Sender<Result<Vec<ModelInfo>, String>>,
    media: Option<comfy::ComfyStatus>,
    media_rx: Receiver<MediaEvent>,
    media_tx: Sender<MediaEvent>,
    media_busy: Option<String>,
    media_log: Vec<String>,
    media_selected: usize,
    // Mouse + scroll state (2026-11-12). The hit rect/offset are
    // stashed by the media renderer for click mapping.
    models_scroll: usize,
    hit_media_list: Rect,
    hit_media_offset: usize,
    status: String,
}

impl App {
    fn refresh_models(&mut self) {
        self.models = ModelsStatus::Loading;
        let tx = self.models_tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(ollama::fetch_models());
        });
    }

    fn refresh_media(&mut self) {
        let tx = self.media_tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(MediaEvent::Gathered(Box::new(comfy::gather())));
        });
    }

    /// Run a comfy-cli action (install / launch / stop) on a thread.
    /// Output lines stream into the media log live, as progress.
    fn run_media_action(
        &mut self,
        label: &str,
        action: fn(Sender<String>) -> Result<String, String>,
    ) {
        if self.media_busy.is_some() {
            return;
        }
        self.media_busy = Some(label.to_string());
        self.status = format!("comfy: {label}…");
        self.media_log_push(&format!("— {label}: started"));
        let tx = self.media_tx.clone();
        let (line_tx, line_rx) = channel::<String>();
        let fwd_tx = tx.clone();
        std::thread::spawn(move || {
            while let Ok(line) = line_rx.recv() {
                let _ = fwd_tx.send(MediaEvent::LogLine(line));
            }
        });
        let label = label.to_string();
        std::thread::spawn(move || {
            let result = action(line_tx);
            let _ = tx.send(MediaEvent::ActionDone { label, result });
        });
    }

    fn media_log_push(&mut self, line: &str) {
        for l in line.lines() {
            self.media_log.push(l.to_string());
        }
        let excess = self.media_log.len().saturating_sub(60);
        if excess > 0 {
            self.media_log.drain(..excess);
        }
    }

    // --------------------------------------------------------------
    // Mouse (2026-11-12, Mel's ask): click to select, wheel to
    // scroll. Keyboard paths are untouched and share these same
    // action methods.
    // --------------------------------------------------------------

    fn handle_mouse(&mut self, m: MouseEvent) {
        match m.kind {
            MouseEventKind::Down(MouseButton::Left) => self.mouse_click(m.column, m.row),
            MouseEventKind::ScrollUp => self.mouse_scroll(true),
            MouseEventKind::ScrollDown => self.mouse_scroll(false),
            _ => {}
        }
    }

    /// Map a click inside a bordered list rect to an item index,
    /// accounting for the border and the list's scroll offset.
    fn row_in(&self, rect: Rect, offset: usize, col: u16, row: u16) -> Option<usize> {
        if rect.width < 2 || rect.height < 2 {
            return None;
        }
        if col <= rect.x || row <= rect.y {
            return None;
        }
        if col >= rect.x + rect.width - 1 || row >= rect.y + rect.height - 1 {
            return None;
        }
        Some(offset + (row - rect.y - 1) as usize)
    }

    fn mouse_click(&mut self, col: u16, row: u16) {
        if self.screen == Screen::Media {
            let count = self.media.as_ref().map(|m| m.models.len()).unwrap_or(0);
            if let Some(idx) =
                self.row_in(self.hit_media_list, self.hit_media_offset, col, row)
            {
                if idx < count {
                    self.media_selected = idx;
                }
            }
        }
    }

    fn mouse_scroll(&mut self, up: bool) {
        match self.screen {
            Screen::Media => {
                let count = self.media.as_ref().map(|m| m.models.len()).unwrap_or(0);
                if up {
                    self.media_selected = self.media_selected.saturating_sub(3);
                } else if count > 0 {
                    self.media_selected = (self.media_selected + 3).min(count - 1);
                }
            }
            Screen::Models => {
                if up {
                    self.models_scroll = self.models_scroll.saturating_sub(3);
                } else {
                    self.models_scroll += 3;
                }
            }
        }
    }

    fn drain_channels(&mut self) {
        while let Ok(res) = self.models_rx.try_recv() {
            self.models = match res {
                Ok(m) => ModelsStatus::Ok(m),
                Err(e) => ModelsStatus::Err(e),
            };
        }
        while let Ok(ev) = self.media_rx.try_recv() {
            match ev {
                MediaEvent::Gathered(status) => {
                    self.media = Some(*status);
                    if self.media_selected
                        >= self
                            .media
                            .as_ref()
                            .map(|m| m.models.len())
                            .unwrap_or(0)
                    {
                        self.media_selected = 0;
                    }
                }
                MediaEvent::LogLine(line) => {
                    self.media_log_push(&line);
                }
                MediaEvent::ActionDone { label, result } => {
                    self.media_busy = None;
                    match &result {
                        Ok(_) => {
                            // Output already streamed into the log live.
                            self.status = format!("comfy: {label} done");
                            self.media_log_push(&format!("— {label}: ok"));
                            // Patch the known outcome into the current
                            // state immediately, so the header goes
                            // installing... → daemon off directly
                            // instead of flashing the stale pre-action
                            // state while the refresh gathers (Mel,
                            // 2026-11-12). The gather still confirms.
                            if let Some(m) = &mut self.media {
                                match label.as_str() {
                                    "installing ComfyUI" => m.installed = true,
                                    "stopping daemon" => m.server_up = false,
                                    _ => {}
                                }
                            }
                        }
                        Err(e) => {
                            self.status = format!("comfy: {label} failed — see log");
                            self.media_log_push(&format!("— {label}: FAILED"));
                            // Multi-line errors already streamed into
                            // the log; a one-liner (e.g. spawn failure)
                            // is the only copy, so keep it.
                            if !e.contains('\n') {
                                self.media_log_push(e);
                            }
                        }
                    }
                    self.refresh_media();
                }
            }
        }
    }
}

/// One binary, two front doors (Mel's call, 2026-11-12): bare
/// `readybug` opens the app; any subcommand is the CLI. The split
/// was never about two programs — one name, one download, and the
/// TUI still calls the library in-process.
fn main() -> std::io::Result<()> {
    use std::io::IsTerminal;
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(|s| s.as_str()) {
        None | Some("tui") => {
            if !std::io::stdin().is_terminal() {
                // A game or script calling bare `readybug` gets the
                // usage text, not a TUI sprayed into a pipe.
                if args.is_empty() {
                    cli::usage();
                } else {
                    eprintln!("readybug: the app needs a terminal");
                }
                std::process::exit(2);
            }
            run_tui()
        }
        Some(_) => std::process::exit(cli::run(&args)),
    }
}

fn run_tui() -> std::io::Result<()> {
    let (models_tx, models_rx) = channel();
    let (media_tx, media_rx) = channel();
    let mut app = App {
        screen: Screen::Models,
        models: ModelsStatus::Loading,
        models_rx,
        models_tx,
        media: None,
        media_rx,
        media_tx,
        media_busy: None,
        media_log: Vec::new(),
        media_selected: 0,
        models_scroll: 0,
        hit_media_list: Rect::default(),
        hit_media_offset: 0,
        status: "ready".to_string(),
    };
    app.refresh_models();
    app.refresh_media();

    let mut terminal = ratatui::init();
    // Mouse on (Mel, 2026-11-12): clicks select, wheel scrolls —
    // the app should feel like a regular app.
    let _ = execute!(
        std::io::stdout(),
        crossterm::event::EnableMouseCapture
    );
    let result = run(&mut terminal, &mut app);
    let _ = execute!(
        std::io::stdout(),
        crossterm::event::DisableMouseCapture
    );
    ratatui::restore();
    result
}

fn run(terminal: &mut ratatui::DefaultTerminal, app: &mut App) -> std::io::Result<()> {
    loop {
        app.drain_channels();
        terminal.draw(|f| ui(f, app))?;
        if event::poll(Duration::from_millis(80))? {
            let ev = event::read()?;
            if let Event::Mouse(m) = ev {
                app.handle_mouse(m);
                continue;
            }
            if let Event::Key(key) = ev {
                if key.kind != KeyEventKind::Press {
                    continue;
                }
                if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
                    break;
                }
                match app.screen {
                    Screen::Models => match key.code {
                        KeyCode::Char('q') | KeyCode::Esc => break,
                        KeyCode::Char('g') => {
                            app.refresh_media();
                            app.screen = Screen::Media;
                        }
                        KeyCode::Char('r') => app.refresh_models(),
                        KeyCode::Up | KeyCode::Char('k') => {
                            app.models_scroll = app.models_scroll.saturating_sub(1);
                        }
                        KeyCode::Down | KeyCode::Char('j') => {
                            app.models_scroll += 1;
                        }
                        KeyCode::PageUp => {
                            app.models_scroll = app.models_scroll.saturating_sub(10);
                        }
                        KeyCode::PageDown => {
                            app.models_scroll += 10;
                        }
                        _ => {}
                    },
                    Screen::Media => {
                        let count = app.media.as_ref().map(|m| m.models.len()).unwrap_or(0);
                        match key.code {
                            KeyCode::Esc | KeyCode::Char('q') => app.screen = Screen::Models,
                            KeyCode::Up | KeyCode::Char('k') => {
                                app.media_selected = app.media_selected.saturating_sub(1);
                            }
                            KeyCode::Down | KeyCode::Char('j') => {
                                if app.media_selected + 1 < count {
                                    app.media_selected += 1;
                                }
                            }
                            KeyCode::PageUp => {
                                app.media_selected = app.media_selected.saturating_sub(10);
                            }
                            KeyCode::PageDown => {
                                if count > 0 {
                                    app.media_selected =
                                        (app.media_selected + 10).min(count - 1);
                                }
                            }
                            KeyCode::Char('r') => app.refresh_media(),
                            KeyCode::Char('i') => {
                                match app.media.as_ref() {
                                    Some(m) if m.cli_version.is_none() => {
                                        app.status =
                                            "comfy-cli not found — install it first: pip install comfy-cli"
                                                .to_string();
                                    }
                                    Some(m) if m.installed => {
                                        app.status =
                                            "workspace already installed".to_string();
                                    }
                                    _ => app.run_media_action("installing ComfyUI", comfy::install),
                                }
                            }
                            KeyCode::Char('L') => {
                                match app.media.as_ref() {
                                    Some(m) if m.server_up => {
                                        app.status = "comfy daemon already running".to_string();
                                    }
                                    Some(m) if !m.installed => {
                                        app.status =
                                            "install the workspace first (i)".to_string();
                                    }
                                    _ => app.run_media_action("starting daemon", comfy::launch),
                                }
                            }
                            KeyCode::Char('S') => {
                                match app.media.as_ref() {
                                    Some(m) if !m.server_up => {
                                        app.status = "comfy daemon is not running".to_string();
                                    }
                                    _ => app.run_media_action("stopping daemon", comfy::stop),
                                }
                            }
                            KeyCode::Char('y') => {
                                if app.media_busy.is_none() {
                                    match comfy::write_yaml() {
                                        Ok(path) => {
                                            app.status = format!(
                                                "model paths linked: {}",
                                                path.display()
                                            );
                                            app.media_log_push(&format!(
                                                "— yaml written: {}",
                                                path.display()
                                            ));
                                        }
                                        Err(e) => {
                                            app.status = format!("yaml: {e}");
                                        }
                                    }
                                    app.refresh_media();
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

fn ollama_status(app: &App) -> (String, Color) {
    match &app.models {
        ModelsStatus::Loading => ("ollama: …".to_string(), DIM),
        ModelsStatus::Ok(m) => (format!("ollama: ● {} models", m.len()), Color::Green),
        ModelsStatus::Err(_) => ("ollama: ○ not detected".to_string(), Color::Red),
    }
}

fn comfy_status(app: &App) -> (String, Color) {
    // An install in flight gets its own header state (Mel's ask,
    // 2026-11-12): yellow, so "something is happening" reads at a
    // glance even from across the room.
    if app.media_busy.as_deref() == Some("installing ComfyUI") {
        return ("comfy: ○ installing...".to_string(), Color::Yellow);
    }
    match &app.media {
        None => ("comfy: …".to_string(), DIM),
        Some(m) if m.server_up => ("comfy: ● daemon up".to_string(), Color::Green),
        Some(m) if m.installed => ("comfy: ○ daemon off".to_string(), DIM),
        Some(_) => ("comfy: ○ not installed".to_string(), Color::Red),
    }
}

fn ui(f: &mut Frame, app: &mut App) {
    // No minimum-size gate: render at whatever size the terminal is.
    // Layout may look squished when tiny, but it always displays.
    let area = f.area();
    let rows = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .split(area);

    let (stat, stat_color) = ollama_status(app);
    let (cstat, cstat_color) = comfy_status(app);
    let header = Paragraph::new(Line::from(vec![
        Span::styled(
            " READY BUG ",
            Style::default().fg(Color::Black).bg(PINK).add_modifier(Modifier::BOLD),
        ),
        Span::raw("  local model manager   "),
        Span::styled(stat, Style::default().fg(stat_color)),
        Span::raw("   "),
        Span::styled(cstat, Style::default().fg(cstat_color)),
    ]));
    f.render_widget(header, rows[0]);

    match app.screen {
        Screen::Models => ui_models(f, app, rows[1]),
        Screen::Media => ui_media(f, app, rows[1]),
    }

    let status = Paragraph::new(format!(" {}", app.status)).style(Style::default().fg(DIM));
    f.render_widget(status, rows[2]);
    let hints = match app.screen {
        Screen::Models => " ↑↓ scroll · g comfy · r refresh · q quit",
        Screen::Media => " ↑↓ scroll · i install · L launch daemon · S stop · y link shared models · r refresh · esc back",
    };
    let footer = Paragraph::new(hints).style(Style::default().fg(DIM));
    f.render_widget(footer, rows[3]);
}

fn ui_media(f: &mut Frame, app: &mut App, area: Rect) {
    let rows = Layout::vertical([Constraint::Length(14), Constraint::Min(0)]).split(area);
    let block = Block::default().borders(Borders::ALL).title(" comfy daemon ");
    let Some(m) = &app.media else {
        let p = Paragraph::new("looking for comfy…").block(block);
        f.render_widget(p, rows[0]);
        return;
    };

    let mut lines: Vec<Line> = Vec::new();
    match &m.cli_version {
        Some(v) => lines.push(Line::from(format!("comfy-cli:  {v}"))),
        None => lines.push(Line::from(vec![
            Span::styled("comfy-cli:  NOT FOUND", Style::default().fg(Color::Red)),
            Span::raw("  — install it with: pip install comfy-cli"),
        ])),
    }
    lines.push(Line::from(format!(
        "workspace:  {}  ({})",
        m.workspace.display(),
        if m.installed { "installed" } else { "not installed — i to install" }
    )));
    lines.push(Line::from(match &m.gpu.name {
        Some(name) => format!("gpu:        {name}  (install {})", m.gpu.flag()),
        None => format!(
            "gpu:        none detected  (install {})",
            m.gpu.flag()
        ),
    }));
    if m.server_up {
        lines.push(Line::from(vec![
            Span::styled("daemon:     ● running", Style::default().fg(Color::Green)),
            Span::raw(format!("  {}", m.server_url)),
        ]));
    } else {
        lines.push(Line::from(
            "daemon:     ○ not running  (L to launch, once installed)",
        ));
    }
    match &m.shared_dir {
        Some(d) => lines.push(Line::from(format!("shared lib: {}", d.display()))),
        None => lines.push(Line::from(
            "shared lib: no Comfy Desktop shared library found",
        )),
    }
    lines.push(Line::from(format!(
        "model yaml: {}",
        if m.yaml_linked {
            "linked — the daemon reads the shared library"
        } else {
            "not linked — y writes extra_model_paths.yaml"
        }
    )));
    if m.duplicate_count > 0 {
        lines.push(Line::from(Span::styled(
            format!(
                "⚠ {} file(s) look like duplicates (same name + size in 2+ places) — yours to sort out",
                m.duplicate_count
            ),
            Style::default().fg(Color::Yellow),
        )));
    }
    if let Some(busy) = &app.media_busy {
        lines.push(Line::from(Span::styled(
            format!("⏳ {busy}…"),
            Style::default().fg(PINK),
        )));
    }
    let log_room = 14usize.saturating_sub(lines.len() + 2);
    if log_room > 0 && !app.media_log.is_empty() {
        lines.push(Line::from(""));
        for l in app.media_log.iter().rev().take(log_room).rev() {
            lines.push(Line::from(Span::styled(
                format!("  {l}"),
                Style::default().fg(DIM),
            )));
        }
    }
    let p = Paragraph::new(lines).block(block);
    f.render_widget(p, rows[0]);

    let items: Vec<ListItem> = m
        .models
        .iter()
        .map(|mm| {
            let mut spans = vec![
                Span::styled(format!("{:<16}", mm.category), Style::default().fg(DIM)),
                Span::raw(format!(" {:<44}", mm.name)),
                Span::styled(
                    format!("{:>10}", comfy::format_size(mm.size)),
                    Style::default().fg(DIM),
                ),
                Span::raw(format!("  [{}]", mm.source)),
            ];
            if mm.duplicate {
                spans.push(Span::styled(
                    "  ⚠ dup",
                    Style::default().fg(Color::Yellow),
                ));
            }
            ListItem::new(Line::from(spans))
        })
        .collect();
    let title = format!(" image / video models ({}) ", m.models.len());
    let list = List::new(items)
        .block(Block::default().borders(Borders::ALL).title(title))
        .highlight_style(Style::default().fg(Color::Black).bg(PINK))
        .highlight_symbol("▸ ");
    let mut state = ListState::default();
    if !m.models.is_empty() {
        state.select(Some(app.media_selected.min(m.models.len() - 1)));
    }
    f.render_stateful_widget(list, rows[1], &mut state);
    app.hit_media_list = rows[1];
    app.hit_media_offset = state.offset();
}

fn ui_models(f: &mut Frame, app: &mut App, area: Rect) {
    let block = Block::default().borders(Borders::ALL).title(" ollama models ");
    match &app.models {
        ModelsStatus::Loading => {
            let p = Paragraph::new("looking for ollama…").block(block);
            f.render_widget(p, area);
        }
        ModelsStatus::Err(e) => {
            let p = Paragraph::new(vec![
                Line::from(Span::styled(format!("ollama {e}"), Style::default().fg(Color::Red))),
                Line::from(""),
                Line::from(format!("expected it at {}", ollama::base_url())),
                Line::from("start ollama, then press r to refresh"),
            ])
            .block(block);
            f.render_widget(p, area);
        }
        ModelsStatus::Ok(models) => {
            let mut lines = vec![
                Line::from(Span::styled(
                    format!("{:<28} {:>10}   pulled", "name", "size"),
                    Style::default().fg(DIM),
                )),
                Line::from(""),
            ];
            for m in models {
                let date = m.modified_at.get(..10).unwrap_or(&m.modified_at);
                lines.push(Line::from(format!(
                    "{:<28} {:>10}   {}",
                    m.name,
                    ollama::format_size(m.size),
                    date
                )));
            }
            if models.is_empty() {
                lines.push(Line::from("no models installed yet — the browser is next on the list"));
            }
            // Wheel / PgUp / PgDn scroll the table (clamped here,
            // where the real height is known).
            let inner_h = area.height.saturating_sub(2) as usize;
            let max_scroll = lines.len().saturating_sub(inner_h.max(1));
            if app.models_scroll > max_scroll {
                app.models_scroll = max_scroll;
            }
            let p = Paragraph::new(lines)
                .block(block)
                .scroll((app.models_scroll as u16, 0));
            f.render_widget(p, area);
        }
    }
}
