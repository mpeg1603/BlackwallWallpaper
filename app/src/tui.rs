//! `blackwall tui` — remote control panel for a running daemon.
//!
//! Layout (Option A): content browser (effects + images) | details panel with
//! parameter sliders or an inline image preview | outputs panel showing every
//! monitor's current assignment. All changes are sent to the daemon over its
//! JSON socket (`blackwall_core::daemon::request`) and persist through restarts.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{
    backend::CrosstermBackend,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph, Wrap},
    Frame, Terminal,
};

use blackwall_core::config::Config;
use blackwall_core::daemon;
use blackwall_core::effects;
use blackwall_core::sinks::wayland::list_outputs;

/// FPS cap choices (0 = compositor vsync only).
const FPS_OPTS: [u32; 7] = [144, 120, 100, 60, 50, 30, 0];
/// Slider granularity in steps across a param's full range.
const STEPS: f32 = 48.0;
/// How often to refresh daemon state in the background (for external changes).
const REFRESH_EVERY: Duration = Duration::from_millis(1500);

// ---------------------------------------------------------------- state ------

#[derive(Clone, Debug)]
enum Assign {
    Effect { id: String },
    Image { path: String },
    Folder { dir: String, interval_secs: u64 },
}

/// What the browser panel currently points at.
#[derive(Clone, Debug, PartialEq)]
enum BrowseSel {
    Effect(usize),
    Image(usize),
    PathInput, // typing a raw path in the prompt line
}

struct AppState {
    // Browser.
    images: Vec<PathBuf>,
    sel: BrowseSel,
    tab_images: bool, // false = effects tab, true = images tab
    path_input: String,

    // Effect params (defaults re-seeded on effect change; edited live).
    params: Vec<f32>,
    /// When the last param tweak happened; a trailing-edge debounce flushes the
    /// change to the daemon only after the user stops pressing keys (~350ms),
    /// instead of one full set per keypress (which strobes the wallpaper).
    params_dirty_at: Option<Instant>,

    // Outputs + daemon state.
    outputs: Vec<(String, u32, u32)>,
    assignments: std::collections::HashMap<String, Assign>,
    sel_output: usize,

    fps_idx: usize,
    focus: u8, // 0 browser | 1 details/params | 2 outputs
    /// Focused row inside the details panel (0 = description, then params).
    details_row: usize,
    daemon_ok: bool,
    status: String,
    last_refresh: Instant,

    // Inline image preview (rebuilt when the selected image changes).
    picker: Option<ratatui_image::picker::Picker>,
    preview_path: Option<PathBuf>,
    preview: Option<PreviewData>,
}

struct PreviewData {
    protocol: ratatui_image::protocol::Protocol,
    /// Panel dims the protocol was encoded for; rebuild when they change.
    built_for: (u16, u16),
    info: String,
}

impl AppState {
    fn new() -> Result<Self, String> {
        let cfg = Config::load();
        let images = scan_wallpapers(&cfg.wallpapers_dir);
        let outputs = list_outputs().map_err(|e| e.to_string())?;

        // Query the daemon; failure is non-fatal (UI shows a banner + retry).
        let (assignments, daemon_ok) = match query_daemon() {
            Ok(map) => (map, true),
            Err(e) => {
                eprintln!("[blackwall tui] {e}");
                (std::collections::HashMap::new(), false)
            }
        };

        // Terminal graphics for previews; None => text-only details panel.
        let picker = ratatui_image::picker::Picker::from_query_stdio().ok();

        let mut st = Self {
            images,
            sel: BrowseSel::Effect(0),
            tab_images: false,
            path_input: String::new(),
            params: vec![],
            outputs,
            assignments,
            sel_output: 0,
            fps_idx: 5, // 30 fps default
            focus: 0,
            details_row: 0,
            daemon_ok,
            status: if daemon_ok { "connected".into() } else { "daemon offline — press r to retry".into() },
            last_refresh: Instant::now(),
            picker,
            preview_path: None,
            preview: None,
            params_dirty_at: None,
        };
        st.seed_params_for_current_effect();
        Ok(st)
    }

    fn selected_output(&self) -> Option<&str> {
        self.outputs.get(self.sel_output).map(|o| o.0.as_str())
    }

    /// Current assignment string for the browser selection (for status line).
    fn assign_for(&self, out: &str) -> String {
        match self.assignments.get(out) {
            Some(Assign::Effect { id }) => format!("effect:{id}"),
            Some(Assign::Image { path }) => format!(
                "image:{}",
                Path::new(path).file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| path.clone())
            ),
            Some(Assign::Folder { dir, interval_secs }) => format!(
                "slideshow:{} every {}m",
                Path::new(dir).file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| dir.clone()),
                (interval_secs + 29) / 60
            ),
            None => "—".into(),
        }
    }

    fn seed_params_for_current_effect(&mut self) {
        if let BrowseSel::Effect(i) = &self.sel {
            if let Some(eff) = effects::all().get(*i) {
                let mut u = blackwall_core::engine::Uniforms::default();
                effects::seed_params(eff, &mut u);
                self.params = u.params.to_vec();
            }
        }
        self.details_row = 0;
    }

    fn move_browser(&mut self, dir: i32) {
        let (len, cur) = match &self.sel {
            BrowseSel::Effect(i) => (effects::all().len(), *i),
            BrowseSel::Image(i) => (self.images.len(), *i),
            BrowseSel::PathInput => return,
        };
        if len == 0 {
            return;
        }
        let next = (cur as i32 + dir).clamp(0, len as i32 - 1) as usize;
        self.sel = match &self.sel {
            BrowseSel::Effect(_) => BrowseSel::Effect(next),
            _ => BrowseSel::Image(next),
        };
        if matches!(self.sel, BrowseSel::Effect(_)) {
            self.seed_params_for_current_effect();
        } else {
            self.preview_path = None; // force preview rebuild in ui()
        }
    }

    fn adjust_param(&mut self, dir: f32) {
        let BrowseSel::Effect(i) = self.sel else { return };
        let Some(eff) = effects::all().get(i) else { return };
        let row = self.details_row.saturating_sub(1); // row 0 is the description
        if row >= eff.params.len() || row >= self.params.len() {
            return;
        }
        let p = &eff.params[row];
        let span = p.max - p.min;
        self.params[row] = (self.params[row] + dir * span / STEPS).clamp(p.min, p.max);
    }
}

fn query_daemon() -> Result<std::collections::HashMap<String, Assign>, String> {
    let v = daemon::request(&serde_json::json!({"cmd": "query"}))?;
    let mut map = std::collections::HashMap::new();
    if let Some(obj) = v.get("assignments").and_then(|a| a.as_object()) {
        for (name, a) in obj {
            match a.get("kind").and_then(|k| k.as_str()) {
                Some("effect") => {
                    if let Some(id) = a.get("id").and_then(|i| i.as_str()) {
                        map.insert(name.clone(), Assign::Effect { id: id.to_string() });
                    }
                }
                Some("image") => {
                    if let Some(p) = a.get("path").and_then(|p| p.as_str()) {
                        map.insert(name.clone(), Assign::Image { path: p.to_string() });
                    }
                }
                Some("folder") => {
                    if let Some(d) = a.get("dir").and_then(|d| d.as_str()) {
                        let secs = a.get("interval_secs").and_then(|s| s.as_u64()).unwrap_or(1800);
                        map.insert(name.clone(), Assign::Folder { dir: d.to_string(), interval_secs: secs });
                    }
                }
                _ => {}
            }
        }
    }
    Ok(map)
}

fn scan_wallpapers(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
                if matches!(ext.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp") && p.is_file() {
                    out.push(p);
                }
            }
        }
    }
    out.sort();
    out
}

// ---------------------------------------------------------------- driver -----

pub fn run(_initial_effect: &str) -> Result<(), String> {
    let mut state = AppState::new()?;

    enable_raw_mode().map_err(|e| e.to_string())?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen).map_err(|e| e.to_string())?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend).map_err(|e| e.to_string())?;

    let result: Result<(), String> = loop {
        // Periodic daemon refresh picks up changes made outside the TUI.
        if state.last_refresh.elapsed() > REFRESH_EVERY {
            match query_daemon() {
                Ok(map) => {
                    state.assignments = map;
                    state.daemon_ok = true;
                    state.status = "connected".into();
                }
                Err(e) => {
                    state.daemon_ok = false;
                    state.status = format!("daemon offline: {e}");
                }
            }
            state.last_refresh = Instant::now();
        }

        terminal.draw(|f| ui(f, &mut state)).map_err(|e| e.to_string())?;

        // Debounced param flush (fires between polls while no keys are pressed).
        flush_params_debounce(&mut state);

        if !event::poll(Duration::from_millis(60)).map_err(|e| e.to_string())? {
            continue;
        }
        let Event::Key(key) = event::read().map_err(|e| e.to_string())? else { continue };
        if key.kind != KeyEventKind::Press {
            continue;
        }

        // Path-input mode swallows most keys.
        if state.sel == BrowseSel::PathInput {
            match key.code {
                KeyCode::Esc => { state.sel = BrowseSel::Effect(0); state.path_input.clear(); }
                KeyCode::Enter => {
                    let p = std::mem::take(&mut state.path_input).trim().to_string();
                    if !p.is_empty() {
                        // Optional trailing fit spec: "<path> scaling[:anchor]"
                        // e.g. "~/Pictures/w.png fit:top". Paths with spaces are
                        // not supported here (use the CLI for those).
                        let mut parts = p.splitn(2, char::is_whitespace);
                        let path_tok = parts.next().unwrap_or("").to_string();
                        let fit_tok = parts.next().map(str::trim).filter(|t| !t.is_empty());
                        let (scaling, anchor) = match fit_tok {
                            Some(spec) => {
                                let (sc, an) = spec.split_once(':').unwrap_or((spec, ""));
                                if !blackwall_core::images::Scaling::NAMES.contains(&sc.to_ascii_lowercase().as_str()) {
                                    state.status = format!("unknown scaling '{sc}'");
                                    state.sel = BrowseSel::Effect(0);
                                    continue;
                                }
                                let an_norm = an.to_ascii_lowercase();
                                if !an.is_empty() && !blackwall_core::images::Anchor::NAMES.contains(&an_norm.as_str()) {
                                    state.status = format!("unknown anchor '{an}'");
                                    state.sel = BrowseSel::Effect(0);
                                    continue;
                                }
                                (Some(sc.to_ascii_lowercase()), if an.is_empty() { None } else { Some(an_norm) })
                            }
                            None => (None, None),
                        };
                        // Expand ~ and validate before bothering the daemon.
                        let expanded = blackwall_core::config::expand_tilde(&path_tok);
                        if expanded.is_file() {
                            apply(
                                &mut state,
                                &format!(
                                    "{{\"kind\":\"image\",\"path\":{},\"scaling\":{},\"anchor\":{}}}",
                                    serde_json::Value::String(expanded.display().to_string()),
                                    match &scaling { Some(v) => serde_json::json!(v), None => serde_json::Value::Null },
                                    match &anchor { Some(v) => serde_json::json!(v), None => serde_json::Value::Null },
                                ),
                            );
                        } else if expanded.is_dir() {
                            // Directory => slideshow (30-minute rotation).
                            apply(
                                &mut state,
                                &format!(
                                    "{{\"kind\":\"folder\",\"dir\":{},\"interval_secs\":{}}}",
                                    serde_json::Value::String(expanded.display().to_string()),
                                    blackwall_core::config::Assignment::DEFAULT_SLIDESHOW_SECS
                                ),
                            );
                        } else {
                            state.status = format!("not a file or folder: {p}");
                        }
                    } else {
                        state.sel = BrowseSel::Effect(0);
                    }
                }
                KeyCode::Backspace => { state.path_input.pop(); }
                KeyCode::Char(c) => state.path_input.push(c),
                _ => {}
            }
            continue;
        }

        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => { flush_params_debounce(&mut state); break Ok(()); }
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => break Ok(()),

            // Tab cycles panel focus: browser -> details -> outputs.
            KeyCode::Tab => { state.focus = (state.focus + 1) % 3; }

            // Navigation within the focused panel.
            KeyCode::Up | KeyCode::Char('k') => match state.focus {
                0 => state.move_browser(-1),
                1 => state.details_row = state.details_row.saturating_sub(1),
                _ => cycle_output(&mut state, -1),
            },
            KeyCode::Down | KeyCode::Char('j') => match state.focus {
                0 => state.move_browser(1),
                1 => {
                    let rows = param_rows(&state.sel);
                    if state.details_row < rows.saturating_sub(1) {
                        state.details_row += 1;
                    }
                }
                _ => cycle_output(&mut state, 1),
            },

            // Switch browser tabs.
            KeyCode::Char('e') if state.focus == 0 => { state.tab_images = false; state.sel = BrowseSel::Effect(0); }
            KeyCode::Char('w') if state.focus == 0 => { state.tab_images = true; state.sel = if state.images.is_empty() { BrowseSel::PathInput } else { BrowseSel::Image(0) }; }

            // Raw path input for a wallpaper outside the wallpapers dir.
            KeyCode::Char('i') if state.focus == 0 => { state.path_input.clear(); state.sel = BrowseSel::PathInput; }

            // Apply to the selected output.
            KeyCode::Enter => apply_selection(&mut state),

            // Params: left/right adjust when details focused.
            KeyCode::Left | KeyCode::Char('h') if state.focus == 1 => { send_params(&mut state, -1.0); }
            KeyCode::Right | KeyCode::Char('l') if state.focus == 1 => { send_params(&mut state, 1.0); }

            // Output target cycle.
            KeyCode::Char('o') => cycle_output(&mut state, 1),

            // FPS cap (applied with the next set command).
            KeyCode::Char('f') => state.fps_idx = (state.fps_idx + 1) % FPS_OPTS.len(),

            // Manual refresh.
            KeyCode::Char('r') => match query_daemon() {
                Ok(map) => { state.assignments = map; state.daemon_ok = true; state.status = "connected".into(); }
                Err(e) => { state.daemon_ok = false; state.status = format!("daemon offline: {e}"); }
            },

            _ => {}
        }
    };

    disable_raw_mode().map_err(|e| e.to_string())?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen).map_err(|e| e.to_string())?;
    result
}

fn param_rows(sel: &BrowseSel) -> usize {
    match sel {
        BrowseSel::Effect(i) => effects::all().get(*i).map(|e| e.params.len() + 1).unwrap_or(0), // +1 = description row
        _ => 0,
    }
}

fn cycle_output(state: &mut AppState, dir: i32) {
    if state.outputs.is_empty() {
        return;
    }
    let n = state.outputs.len() as i32;
    state.sel_output = (state.sel_output as i32 + dir).rem_euclid(n) as usize;
}

/// Apply the browser selection to the selected output via the daemon.
fn apply_selection(state: &mut AppState) {
    match &state.sel {
        BrowseSel::Effect(i) => {
            if let Some(eff) = effects::all().get(*i) {
                apply(
                    state,
                    &format!(
                        "{{\"kind\":\"effect\",\"id\":\"{}\",\"params\":{}}}",
                        eff.id,
                        params_json(&state.params)
                    ),
                );
            }
        }
        BrowseSel::Image(i) => {
            if let Some(p) = state.images.get(*i) {
                apply(state, &format!("{{\"kind\":\"image\",\"path\":{}}}", serde_json::Value::String(p.display().to_string())));
            }
        }
        BrowseSel::PathInput => {} // handled in input loop
    }
}

fn params_json(params: &[f32]) -> String {
    let arr: Vec<serde_json::Value> = params.iter().map(|v| serde_json::json!(v)).collect();
    serde_json::Value::Array(arr).to_string()
}

/// Push an assignment JSON to the daemon for the selected output.
fn apply(state: &mut AppState, assignment_json: &str) {
    let Some(target) = state.selected_output().map(|s| s.to_string()) else {
        state.status = "no outputs available".into();
        return;
    };
    let req = serde_json::json!({
        "cmd": "set",
        "target": target,
        "assignment": serde_json::from_str::<serde_json::Value>(assignment_json).unwrap_or_default(),
        "fps": FPS_OPTS[state.fps_idx],
    });
    match daemon::request(&req) {
        Ok(v) if v.get("ok").and_then(|o| o.as_bool()) == Some(true) => {
            let applied = serde_json::to_string(v.get("applied").unwrap_or(&serde_json::Value::Null)).unwrap_or_default();
            state.status = format!("applied to {applied}");
            // Reflect locally right away (before the next refresh tick).
            if let Ok(map) = query_daemon() {
                state.assignments = map;
            }
        }
        Ok(v) => state.status = v.get("error").and_then(|e| e.as_str()).unwrap_or("daemon rejected request").to_string(),
        Err(e) => state.status = format!("daemon unreachable: {e}"),
    }
}

/// Adjust the focused slider; the actual daemon push is debounced until the
/// user pauses (see `flush_params_debounce`), so holding a key doesn't queue
/// a storm of updates that strobe the wallpaper.
fn send_params(state: &mut AppState, dir: f32) {
    let BrowseSel::Effect(_) = state.sel else { return };
    let row = state.details_row.saturating_sub(1); // row 0 is the description
    if row >= state.params.len() {
        return;
    }
    state.adjust_param(dir);
    state.params_dirty_at = Some(Instant::now());
}

/// Trailing-edge debounce: once no keypress touched a param for ~350ms, push
/// the current values to the daemon exactly once. Also flushes on quit so the
/// final position always lands.
const PARAM_DEBOUNCE: Duration = Duration::from_millis(350);

fn flush_params_debounce(state: &mut AppState) {
    let Some(dirty) = state.params_dirty_at else { return };
    if dirty.elapsed() >= PARAM_DEBOUNCE {
        state.params_dirty_at = None;
        apply_selection(state);
    }
}

// ------------------------------------------------------------------- ui ------

fn ui(f: &mut Frame, state: &mut AppState) {
    f.render_widget(Clear, f.area());

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(5), Constraint::Length(3)])
        .split(f.area());

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(30), Constraint::Percentage(45), Constraint::Percentage(25)])
        .split(rows[0]);

    render_browser(f, cols[0], state);
    render_details(f, cols[1], state);
    render_outputs(f, cols[2], state);
    render_footer(f, rows[1], state);
}

fn panel_border<'a>(title: &'a str, focused: bool) -> Block<'a> {
    let style = if focused {
        Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::DarkGray)
    };
    Block::default().borders(Borders::ALL).border_style(style).title(format!(" {title} "))
}

fn render_browser(f: &mut Frame, area: Rect, state: &AppState) {
    let mut lines = Vec::new();

    // Tab headers.
    let eff_tab = if !state.tab_images { "▶ Effects" } else { "  Effects" };
    let img_tab = if state.tab_images { "▶ Images" } else { "  Images" };
    lines.push(Line::from(vec![
        Span::styled(eff_tab, Style::default().fg(if !state.tab_images { Color::White } else { Color::DarkGray }).add_modifier(Modifier::BOLD)),
        Span::raw("   "),
        Span::styled(img_tab, Style::default().fg(if state.tab_images { Color::White } else { Color::DarkGray }).add_modifier(Modifier::BOLD)),
    ]));
    lines.push(Line::from(""));

    let current = state.selected_output().map(|o| state.assign_for(o)).unwrap_or_default();

    if !state.tab_images {
        for (i, e) in effects::all().iter().enumerate() {
            let selected = matches!(state.sel, BrowseSel::Effect(j) if j == i);
            let running = current.contains(&format!("effect:{}", e.id)) && state.focus != 1;
            let marker = if selected { "▶ " } else { "  " };
            let name_style = if selected {
                Style::default().fg(Color::White).add_modifier(Modifier::BOLD)
            } else if running {
                Style::default().fg(Color::Green)
            } else {
                Style::default()
            };
            lines.push(Line::from(vec![
                Span::styled(marker, Style::default().fg(Color::Cyan)),
                Span::styled(e.name.to_string(), name_style),
                Span::styled(if running { " ●" } else { "" }, Style::default().fg(Color::Green)),
            ]));
        }
    } else {
        if state.images.is_empty() {
            lines.push(Line::from(Span::styled(
                format!("no wallpapers found in {}", Config::load().wallpapers_dir.display()),
                Style::default().dim(),
            )));
            lines.push(Line::from(Span::styled("press 'i' to type a path", Style::default().dim())));
        }
        for (i, p) in state.images.iter().enumerate() {
            let selected = matches!(state.sel, BrowseSel::Image(j) if j == i);
            let name = p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
            let running = current.contains(&name);
            let marker = if selected { "▶ " } else { "  " };
            lines.push(Line::from(vec![
                Span::styled(marker, Style::default().fg(Color::Cyan)),
                Span::styled(name, if selected || running { Style::default().add_modifier(Modifier::BOLD) } else { Style::default() }),
                Span::styled(if running { " ●" } else { "" }, Style::default().fg(Color::Green)),
            ]));
        }
    }

    let para = Paragraph::new(lines).block(panel_border("blackwall — browse", state.focus == 0));
    f.render_widget(para, area);
}

fn render_details(f: &mut Frame, area: Rect, state: &mut AppState) {
    match state.sel {
        BrowseSel::Effect(i) => render_effect_details(f, area, state, i),
        _ => render_image_details(f, area, state),
    }
}

fn render_effect_details(f: &mut Frame, area: Rect, state: &AppState, idx: usize) {
    let Some(eff) = effects::all().get(idx) else { return };
    let mut lines = vec![
        Line::from(Span::styled(eff.description.to_string(), Style::default().italic())),
        Line::from(""),
    ];

    if eff.params.is_empty() {
        lines.push(Line::from(Span::styled("no tunable settings", Style::default().dim())));
    }
    for (i, p) in eff.params.iter().enumerate() {
        let v = state.params.get(i).copied().unwrap_or(p.def);
        let ratio = ((v - p.min) / (p.max - p.min)).clamp(0.0, 1.0);
        let bar_w = area.width.saturating_sub(26) as usize;
        let filled = (ratio * bar_w as f32).round() as usize;
        let selected = state.focus == 1 && state.details_row == i + 1;

        lines.push(Line::from(vec![
            Span::styled(if selected { "❱ " } else { "  " }, Style::default().fg(Color::Cyan)),
            Span::styled(format!("{:<14}", p.name), if selected { Style::default().add_modifier(Modifier::BOLD) } else { Style::default() }),
            Span::styled("▰".repeat(filled), Style::default().fg(if eff.params.len() > 4 { Color::Magenta } else { Color::Blue })),
            Span::styled("▱".repeat(bar_w.saturating_sub(filled)), Style::default().fg(Color::DarkGray)),
            Span::styled(format!(" {v:.2}"), Style::default().fg(Color::Yellow)),
        ]));
    }

    let title = format!(" {} settings ", eff.name);
    let para = Paragraph::new(lines).wrap(Wrap { trim: false }).block(
        panel_border(&title, state.focus == 1)
            .title_bottom(Line::from(Span::styled(" ←→ adjust (live)  Enter apply ", Style::default().fg(Color::DarkGray)))),
    );
    f.render_widget(para, area);
}

fn render_image_details(f: &mut Frame, area: Rect, state: &mut AppState) {
    // Path input prompt.
    if state.sel == BrowseSel::PathInput {
        let para = Paragraph::new(vec![
            Line::from(Span::styled(
                "Wallpaper path or folder — optional fit: <path> scaling[:anchor]  (Enter applies, Esc cancels)",
                Style::default().dim(),
            )),
            Line::from(""),
            Line::from(format!("{}▏", state.path_input)),
        ])
        .block(panel_border(" image path ", true));
        f.render_widget(para, area);
        return;
    }

    let Some(idx) = (match &state.sel { BrowseSel::Image(i) => Some(*i), _ => None }) else {
        // Fallback: nothing selected (empty dir).
        let para = Paragraph::new(Line::from(Span::styled("select an image to preview", Style::default().dim())))
            .block(panel_border(" preview ", state.focus == 1));
        f.render_widget(para, area);
        return;
    };

    let path = state.images.get(idx).cloned();
    let Some(path) = path else { return };

    // Rebuild the inline preview only when the selection changes.
    if state.preview_path.as_deref() != Some(path.as_path()) || state.picker.is_none() {
        state.preview = None;
        state.preview_path = Some(path.clone());
    }

    let needs_build = state.preview.is_none();
    if needs_build {
        match build_preview(&path, inner_area0(area)) {
            Ok(pd) => state.preview = Some(pd),
            Err(e) => {
                let para = Paragraph::new(Line::from(Span::styled(format!("preview unavailable: {e}"), Style::default().dim())))
                    .block(panel_border(" preview ", state.focus == 1));
                f.render_widget(para, area);
                return;
            }
        }
    }

    if state.preview.is_none() {
        return;
    }
    // Reserve the top lines for file info, render the image below.
    let inner = Block::default()
        .borders(Borders::ALL)
        .border_style(if state.focus == 1 { Style::default().fg(Color::Cyan) } else { Style::default().fg(Color::DarkGray) })
        .title(format!(" {} ", path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default()));
    let inner_area = inner.inner(area);
    f.render_widget(inner, area);

    if state.picker.is_some() {
        use ratatui_image::Image as RatatuiImageWidget;
        // Rebuild against the actual inner size when the panel changed shape.
        let needs_rebuild = state.preview.as_ref().map(|pd| pd.built_for != (inner_area.width, inner_area.height)).unwrap_or(true);
        if needs_rebuild {
            state.preview = build_preview(&path, inner_area).ok();
        }
        let Some(data) = &state.preview else { return };
        let img_h = data.built_for.1.saturating_sub(2).max(1); // leave room for info line
        f.render_widget(RatatuiImageWidget::new(&data.protocol), ratatui::layout::Rect {
            x: inner_area.x + 1,
            y: inner_area.y + 1,
            width: data.built_for.0.saturating_sub(2).max(1),
            height: img_h,
        });
        if !data.info.is_empty() {
            f.render_widget(Paragraph::new(Line::from(Span::styled(&data.info, Style::default().dim()))), ratatui::layout::Rect {
                x: inner_area.x + 1,
                y: inner_area.y + img_h,
                width: data.built_for.0.saturating_sub(2).max(1),
                height: 1,
            });
        }
    } else if let Some(data) = &state.preview {
        // No graphics protocol: show file info as text.
        let para = Paragraph::new(Line::from(Span::styled(&data.info, Style::default().dim())))
            .block(Block::default());
        f.render_widget(para, inner_area);
    }
}

fn inner_area0(area: Rect) -> Rect {
    ratatui::layout::Rect { x: area.x + 1, y: area.y + 1, width: area.width.saturating_sub(2), height: area.height.saturating_sub(2) }
}

/// Decode frame 0 of an image file and encode it for the terminal's protocol.
fn build_preview(path: &Path, area: Rect) -> Result<PreviewData, String> {
    let frames = blackwall_core::images::decode(path).map_err(|e| e.to_string())?;
    let info = if frames.frame_count > 1 {
        let total_s: f64 = frames.durations_ms.iter().sum::<u32>() as f64 / 1000.0;
        format!("{}x{} · {} frames · {:.1}s loop", frames.width, frames.height, frames.frame_count, total_s)
    } else {
        format!("{}x{}", frames.width, frames.height)
    };

    let rgba = image::RgbaImage::from_raw(frames.width, frames.height, frames.rgba[..frames.width as usize * frames.height as usize * 4].to_vec())
        .ok_or_else(|| "frame buffer size mismatch".to_string())?;
    let dyn_img = image::DynamicImage::ImageRgba8(rgba);

    let picker = ratatui_image::picker::Picker::from_query_stdio().map_err(|e| e.to_string())?;
    let fs = picker.font_size();
    // Target size in cells within the given inner area.
    let cols = ((area.width as u32 / fs.width.max(1) as u32).max(1)) as u16;
    let rows = ((area.height.saturating_sub(2) as u32 / fs.height.max(1) as u32).max(1)) as u16;
    let size = ratatui::layout::Size::new(cols, rows);

    let protocol = picker.new_protocol(dyn_img, size, ratatui_image::Resize::Fit(None)).map_err(|e| e.to_string())?;
    Ok(PreviewData { protocol, built_for: (area.width, area.height), info })
}

fn render_outputs(f: &mut Frame, area: Rect, state: &AppState) {
    let mut lines = Vec::new();
    if state.outputs.is_empty() {
        lines.push(Line::from(Span::styled("no outputs detected", Style::default().dim())));
    }
    for (i, (name, w, h)) in state.outputs.iter().enumerate() {
        let selected = i == state.sel_output;
        let marker = if selected { "▶ " } else { "  " };
        lines.push(Line::from(vec![
            Span::styled(marker, Style::default().fg(Color::Cyan)),
            Span::styled(
                format!("{name}"),
                if selected { Style::default().add_modifier(Modifier::BOLD) } else { Style::default() },
            ),
        ]));
        lines.push(Line::from(Span::styled(format!("   {w}x{h}  {}", state.assign_for(name)), Style::default().dim())));
    }

    let para = Paragraph::new(lines).block(
        panel_border(" outputs ", state.focus == 2)
            .title_bottom(Line::from(Span::styled(" o cycle target ", Style::default().fg(Color::DarkGray)))),
    );
    f.render_widget(para, area);
}

fn render_footer(f: &mut Frame, area: Rect, state: &AppState) {
    let fps = FPS_OPTS[state.fps_idx];
    let status_color = if state.daemon_ok { Color::Green } else { Color::Red };

    let line = Line::from(vec![
        Span::styled(" target ", Style::default().fg(Color::DarkGray)),
        Span::styled(
            state.selected_output().unwrap_or("?").to_string(),
            Style::default().fg(Color::Green).add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!("  fps {}  ", if fps == 0 { "vsync".into() } else { format!("{fps}") }), Style::default().fg(Color::Yellow)),
        Span::styled("│ ", Style::default().fg(Color::DarkGray)),
        Span::styled(format!(" {} ", state.status), Style::default().fg(status_color).add_modifier(Modifier::BOLD)),
        Span::styled(
            " │ Tab focus  ↑↓ move  Enter apply  e/w tabs  i path  f fps  r refresh  q quit",
            Style::default().dim(),
        ),
    ]);
    let para = Paragraph::new(line).alignment(Alignment::Left).block(Block::default().borders(Borders::ALL));
    f.render_widget(para, area);
}