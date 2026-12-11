//! `blackwall tui` — remote control panel for a running daemon.
//!
//! Four top-level sections (Tab cycles them): **Effects | Images | Settings | Outputs**.
//! The Images section is driven by persisted *sources*: wallpaper folders the
//! user adds (`-`), scanned recursively for images; each source row doubles as a
//! one-key slideshow assignment, its images apply as plain wallpapers. All
//! changes go to the daemon over its JSON socket and persist through restarts.
//!
//! Resize hardening: every index/scroll offset is clamped after `Event::Resize`,
//! render math uses saturating arithmetic plus [`clip_rect`], previews rebuild at
//! new dims (`PreviewData.built_for`), and the event loop runs under a panic
//! guard that always restores the terminal.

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

mod layout;
mod sources;
use layout::{clamp_cursor, clip_rect, scroll_offset};
use sources::{build_items, build_items_with_sort, ImageItem};

/// FPS cap choices (0 = compositor vsync only).
const FPS_OPTS: [u32; 7] = [144, 120, 100, 60, 50, 30, 0];
/// Slider granularity in steps across a param's full range.
const STEPS: f32 = 48.0;
/// How often to refresh daemon state in the background (for external changes).
const REFRESH_EVERY: Duration = Duration::from_millis(1500);
/// Trailing-edge debounce for live param edits (~350ms of quiet => one push),
/// so holding a key doesn't queue a storm that strobes the wallpaper.
const PARAM_DEBOUNCE: Duration = Duration::from_millis(350);

// ---------------------------------------------------------------- sections ---

/// Top tab bar, in order; `1`..=`4` jump straight to a section's first stop.
const SECTION_NAMES: [&str; 4] = ["Effects", "Images", "Settings", "Outputs"];

/// Focus stops, cycled by Tab (Shift+Tab reverses). Two stops live in the
/// Effects section (list vs sliders), the rest are one-per-section — so "Tab
/// cycles sections or panels" both hold. Each stop implies its section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    EffectList,
    Params,
    Images,
    Settings,
    Outputs,
}

const FOCUS_ORDER: [Focus; 5] = [Focus::EffectList, Focus::Params, Focus::Images, Focus::Settings, Focus::Outputs];

impl Focus {
    fn next(self) -> Self {
        let i = FOCUS_ORDER.iter().position(|f| *f == self).unwrap_or(0);
        FOCUS_ORDER[(i + 1) % FOCUS_ORDER.len()]
    }
    fn prev(self) -> Self {
        let i = FOCUS_ORDER.iter().position(|f| *f == self).unwrap_or(0);
        FOCUS_ORDER[(i + FOCUS_ORDER.len() - 1) % FOCUS_ORDER.len()]
    }
    /// Index into [`SECTION_NAMES`] for the tab bar.
    fn section(self) -> usize {
        match self {
            Focus::EffectList | Focus::Params => 0,
            Focus::Images => 1,
            Focus::Settings => 2,
            Focus::Outputs => 3,
        }
    }
}

// ------------------------------------------------------------- state types ---

#[derive(Clone, Debug)]
enum Assign {
    Effect { id: String },
    Image { path: String },
    Folder { dir: String, interval_secs: u64 },
}

/// Inline path prompt. `add_source` = registering a wallpaper source folder;
/// otherwise the legacy free-form assign mode (`<path> [scaling[:anchor]]`).
struct Prompt {
    add_source: bool,
    buf: String,
}

struct AppState {
    cfg: Config,
    focus: Focus,

    // Effects section.
    sel_effect: usize,
    params: Vec<f32>,
    /// When the last param tweak happened; a trailing-edge debounce flushes the
    /// change to the daemon only after the user stops pressing keys.
    params_dirty_at: Option<Instant>,
    details_row: usize, // row 0 = description + system name, then one row per param
    top_effects: usize, // scroll offsets (kept so the cursor stays visible)
    top_params: usize,

    // Images section: persisted sources + their scanned contents.
    items: Vec<ImageItem>,
    labels: Vec<String>,   // display name per item (collision-disambiguated)
    counts: Vec<usize>,    // image count for Source rows (0 elsewhere)
    image_sel: usize,
    top_images: usize,
    prompt: Option<Prompt>,
    
    // Image settings for current selection (scaling/anchor/interval).
    sel_scaling_idx: usize,       // index into SCALING_OPTS
    sel_anchor_idx: usize,        // index into ANCHOR_OPTS  
    sel_interval_mins: u32,       // slideshow interval in minutes
    
    // Outputs + daemon state.
    outputs: Vec<(String, u32, u32)>,
    assignments: std::collections::HashMap<String, Assign>,
    sel_output: usize,
    fps_idx: usize,

    daemon_ok: bool,
    status: String,
    last_refresh: Instant,

    // Inline preview cache (rebuilt on selection change / resize).
    has_graphics: bool,
    preview_path: Option<PathBuf>,
    preview: Option<PreviewData>,
    /// Cached build failure for `preview_path` — shown as a text fallback and
    /// avoids re-decoding a broken image every frame.
    preview_note: Option<(PathBuf, String)>,
}

/// Available scaling modes (matches CLI --scaling).
const SCALING_OPTS: [&str; 4] = ["cover", "fit", "stretch", "tile"];

/// Available anchor points (matches CLI --anchor).
const ANCHOR_OPTS: [&str; 5] = ["middle", "top", "bottom", "left", "right"];

struct PreviewData {
    protocol: ratatui_image::protocol::Protocol,
    /// Panel dims the protocol was encoded for; rebuild when they change.
    built_for: (u16, u16),
    info: String,
}

impl AppState {
    fn new() -> Result<Self, String> {
        let cfg = Config::load();
        // Persist a one-shot legacy wallpapers_dir -> image_dirs migration so
        // it happens exactly once; failure is non-fatal (re-derived next load).
        if cfg.migrated_from_legacy {
            if let Err(e) = cfg.save() {
                eprintln!("[blackwall tui] could not persist migrated image sources: {e}");
            }
        }

        let outputs = list_outputs().map_err(|e| e.to_string())?;

        // Query the daemon; failure is non-fatal (UI shows a banner + retry).
        let (assignments, daemon_ok) = match query_daemon() {
            Ok(map) => (map, true),
            Err(e) => {
                eprintln!("[blackwall tui] {e}");
                (std::collections::HashMap::new(), false)
            }
        };

        // Terminal graphics availability for previews; false => text fallback.
        let has_graphics = ratatui_image::picker::Picker::from_query_stdio().ok().is_some();

        // Capture image settings from config before it's moved into state.
        let initial_scaling_idx = SCALING_OPTS.iter().position(|&s| s == cfg.image_scaling).unwrap_or(0);
        let initial_anchor_idx = ANCHOR_OPTS.iter().position(|&a| a == cfg.image_anchor).unwrap_or(0);

        let mut st = Self {
            cfg,
            focus: Focus::EffectList,
            sel_effect: 0,
            params: vec![],
            params_dirty_at: None,
            details_row: 0,
            top_effects: 0,
            top_params: 0,
            items: Vec::new(),
            labels: Vec::new(),
            counts: Vec::new(),
            image_sel: 0,
            top_images: 0,
            prompt: None,
            
            sel_scaling_idx: initial_scaling_idx,      // cover (default)
            sel_anchor_idx: initial_anchor_idx,        // middle (default)  
            sel_interval_mins: 30,                     // default slideshow interval
            
            outputs,
            assignments,
            sel_output: 0,
            fps_idx: 5, // 30 fps default
            daemon_ok,
            status: if daemon_ok { "connected".into() } else { "daemon offline — press r to retry".into() },
            last_refresh: Instant::now(),
            has_graphics,
            preview_path: None,
            preview: None,
            preview_note: None,
        };
        
        st.rebuild_items();
        st.seed_params_for_current_effect();
        Ok(st)
    }

    fn selected_output(&self) -> Option<&str> {
        self.outputs.get(self.sel_output).map(|o| o.0.as_str())
    }

    /// Current assignment for the target output (for "running" markers).
    fn current_assign(&self) -> Option<&Assign> {
        self.selected_output().and_then(|o| self.assignments.get(o))
    }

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
        if let Some(eff) = effects::all().get(self.sel_effect) {
            let mut u = blackwall_core::engine::Uniforms::default();
            effects::seed_params(eff, &mut u);
            self.params = u.params.to_vec();
        } else {
            self.params = vec![];
        }
        self.details_row = 0;
    }

    /// Move the effect cursor (clamped, no wrap). Re-seeds params only when it
    /// actually changed, so pressing Down at the bottom doesn't reset sliders.
    fn move_effect(&mut self, dir: i32) {
        let len = effects::all().len();
        if len == 0 {
            return;
        }
        let cur = clamp_cursor(self.sel_effect, len);
        let next = (cur as i64 + dir as i64).clamp(0, len as i64 - 1) as usize;
        if next != self.sel_effect {
            self.sel_effect = next;
            self.seed_params_for_current_effect();
        }
    }

    fn move_image(&mut self, dir: i32) {
        let len = self.items.len();
        if len == 0 {
            return;
        }
        let cur = clamp_cursor(self.image_sel, len);
        self.image_sel = (cur as i64 + dir as i64).clamp(0, len as i64 - 1) as usize;
    }

    /// Re-scan every configured source into the flat item list (+labels/counts)
    /// and clamp cursors. Called at startup and whenever sources change.
    fn rebuild_items(&mut self) {
        let (items, labels, counts) = build_items(&self.cfg.image_dirs);
        self.items = items;
        self.labels = labels;
        self.counts = counts;
        self.image_sel = clamp_cursor(self.image_sel, self.items.len());
        self.top_images = self.top_images.min(self.items.len().saturating_sub(1));
    }

    /// Add a source folder (already ~-expanded), persisting the config. Returns
    /// an Ok(status-message) on success for the caller to display.
    fn add_source(&mut self, dir: PathBuf) -> Result<(), String> {
        if self.cfg.image_dirs.contains(&dir) {
            return Err("already a source".into());
        }
        self.cfg.image_dirs.push(dir.clone());
        if let Err(e) = self.cfg.save() {
            // Keep the in-memory change; warn but don't fail the add.
            self.status = format!("source added, but config write failed: {e}");
        } else {
            self.status = format!("added source {}", dir.display());
        }
        let before = self.items.len();
        self.rebuild_items();
        // Jump to the new folder's row (it was appended at the end).
        if self.items.len() > before {
            self.image_sel = self.items.len() - 1;
        }
        Ok(())
    }

    /// Remove the source under `idx` from the list + config. Files on disk are
    /// never touched — only the entry goes away.
    fn remove_source(&mut self, idx: usize) -> Result<(), String> {
        let Some(ImageItem::Source(dir)) = self.items.get(idx).cloned() else {
            return Err("select a 📁 source folder to remove it (images stay until their source goes)".into());
        };
        self.cfg.image_dirs.retain(|p| p != &dir);
        if let Err(e) = self.cfg.save() {
            self.status = format!("source removed here, but config write failed: {e}");
        } else {
            self.status = format!("removed source {} (files kept)", dir.display());
        }
        self.rebuild_items();
        Ok(())
    }

    fn adjust_param(&mut self, dir: f32) {
        let Some(eff) = effects::all().get(self.sel_effect) else { return };
        let row = self.details_row.saturating_sub(1); // row 0 is the description
        if row >= eff.params.len() || row >= self.params.len() {
            return;
        }
        let p = &eff.params[row];
        let span = p.max - p.min;
        if span > 0.0 {
            self.params[row] = (self.params[row] + dir * span / STEPS).clamp(p.min, p.max);
        }
    }

    /// After a terminal resize: clamp every cursor/scroll index and drop the
    /// encoded preview so it rebuilds at the new dimensions. (Render also
    /// recomputes scroll windows via `scroll_offset`, so stale tops self-heal.)
    fn clamp_after_resize(&mut self) {
        self.sel_effect = clamp_cursor(self.sel_effect, effects::all().len());
        self.details_row = clamp_cursor(self.details_row, param_row_count(self.sel_effect));
        self.image_sel = clamp_cursor(self.image_sel, self.items.len());
        self.sel_output = clamp_cursor(self.sel_output, self.outputs.len());
        self.top_effects = self.top_effects.min(effects::all().len());
        self.top_params = self.top_params.min(param_row_count(self.sel_effect));
        self.top_images = self.top_images.min(self.items.len());
        self.preview = None; // force rebuild against the new panel size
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

// ---------------------------------------------------------- pure helpers -----
// (cursor/scroll clamping + rect clipping live in `layout`, the recursive
//  source scan + labeling in `sources` — both unit-tested there.)

fn cycle_output(state: &mut AppState, dir: i32) {
    if state.outputs.is_empty() {
        return;
    }
    let n = state.outputs.len() as i32;
    state.sel_output = (state.sel_output as i32 + dir).rem_euclid(n) as usize;
}

fn param_row_count(sel_effect: usize) -> usize {
    effects::all().get(sel_effect).map(|e| e.params.len() + 1).unwrap_or(0) // +1 = description/system-name row
}

// ---------------------------------------------------------------- driver -----

pub fn run(_initial_effect: &str) -> Result<(), String> {
    // Panic guard: capture the message (stderr is lost under the alternate
    // screen), keep running so we can always restore raw mode + the screen.
    let panics = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    {
        let sink = panics.clone();
        std::panic::set_hook(Box::new(move |info| {
            let msg = info
                .payload()
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| info.payload().downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "unknown panic".into());
            if let Ok(mut v) = sink.lock() {
                v.push(format!("{msg}\n  at {}", info));
            }
        }));
    }

    let mut state = AppState::new()?; // before raw mode: errors print plainly

    enable_raw_mode().map_err(|e| e.to_string())?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen).map_err(|e| e.to_string())?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend).map_err(|e| e.to_string())?;

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| event_loop(&mut state, &mut terminal)));

    // Restore the real screen no matter how we got here.
    let _ = disable_raw_mode();
    let _ = execute!(terminal.backend_mut(), LeaveAlternateScreen);

    let msgs: Vec<String> = panics.lock().map(|v| v.clone()).unwrap_or_default();
    match result {
        Ok(r) => r,
        Err(_) => {
            if !msgs.is_empty() {
                eprintln!("[blackwall tui] internal error — terminal restored:\n{}", msgs.join("\n"));
            }
            Err("tui crashed (see stderr); please report this".into())
        }
    }
}

fn event_loop(state: &mut AppState, terminal: &mut Terminal<CrosstermBackend<io::Stdout>>) -> Result<(), String> {
    loop {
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

        terminal.draw(|f| ui(f, state)).map_err(|e| e.to_string())?;

        // Debounced param flush (fires between polls while no keys are pressed).
        flush_params_debounce(state);

        if !event::poll(Duration::from_millis(60)).map_err(|e| e.to_string())? {
            continue;
        }
        let ev = event::read().map_err(|e| e.to_string())?;

        // Resize: clamp every cursor/scroll and drop the encoded preview so it
        // rebuilds at the new dims (the next draw picks up the new size).
        if matches!(ev, Event::Resize(..)) {
            state.clamp_after_resize();
            continue;
        }
        let Event::Key(key) = ev else { continue };
        if key.kind != KeyEventKind::Press {
            continue;
        }

        // Ctrl-C always quits, even mid-prompt.
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            flush_params_debounce(state);
            return Ok(());
        }

        // Path-input mode swallows most keys (see Prompt).
        if state.prompt.is_some() {
            handle_prompt_key(state, key.code);
            continue;
        }

        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => { flush_params_debounce(state); return Ok(()); }

            // Tab walks the focus ring (two stops inside Effects), Shift+Tab back.
            KeyCode::Tab => state.focus = state.focus.next(),
            KeyCode::BackTab => state.focus = state.focus.prev(),

            // Number keys jump straight to a section's first stop.
            KeyCode::Char('1') => state.focus = Focus::EffectList,
            KeyCode::Char('2') => state.focus = Focus::Images,
            KeyCode::Char('3') => state.focus = Focus::Settings,
            KeyCode::Char('4') => state.focus = Focus::Outputs,

            // Navigation within the focused panel.
            KeyCode::Up | KeyCode::Char('k') => match state.focus {
                Focus::EffectList => state.move_effect(-1),
                Focus::Params => state.details_row = state.details_row.saturating_sub(1),
                Focus::Images => state.move_image(-1),
                Focus::Outputs => cycle_output(state, -1),
                Focus::Settings => {}
            },
            KeyCode::Down | KeyCode::Char('j') => match state.focus {
                Focus::EffectList => state.move_effect(1),
                Focus::Params => {
                    let rows = param_row_count(state.sel_effect);
                    if state.details_row < rows.saturating_sub(1) {
                        state.details_row += 1;
                    }
                }
                Focus::Images => state.move_image(1),
                Focus::Outputs => cycle_output(state, 1),
                Focus::Settings => {}
            },

            // Params: left/right adjust when the sliders panel is focused.
            KeyCode::Left | KeyCode::Char('h') if state.focus == Focus::Params => send_params(state, -1.0),
            KeyCode::Right | KeyCode::Char('l') if state.focus == Focus::Params => send_params(state, 1.0),

            // Apply to the selected output.
            KeyCode::Enter => match state.focus {
                Focus::EffectList | Focus::Params => apply_effect(state),
                Focus::Images => apply_entry(state),
                Focus::Outputs => {
                    if let Some(o) = state.selected_output() {
                        state.status = format!("target output: {o}");
                    } else {
                        state.status = "no outputs available".into();
                    }
                }
                Focus::Settings => state.status = "settings are read-only".into(),
            },

            // Images-section source management.
            KeyCode::Char('-') if state.focus == Focus::Images => {
                state.prompt = Some(Prompt { add_source: true, buf: String::new() });
            }
            KeyCode::Delete | KeyCode::Backspace if state.focus == Focus::Images && key.modifiers.contains(KeyModifiers::CONTROL) => {
                let _ = state.remove_source(state.image_sel); // Ctrl-Backspace too (some keyboards lack Del)
            }
            KeyCode::Delete => {
                if state.focus == Focus::Images {
                    let _ = state.remove_source(state.image_sel);
                }
            }

            // Raw path input for a wallpaper outside any source (legacy mode).
            KeyCode::Char('i') if state.focus == Focus::Images => {
                state.prompt = Some(Prompt { add_source: false, buf: String::new() });
            }
            
            // Image settings cycling when in Images section.
            KeyCode::Char('s') if state.focus == Focus::Images => cycle_scaling(state),
            KeyCode::Char('a') if state.focus == Focus::Images => cycle_anchor(state),
            KeyCode::Char('t') if state.focus == Focus::Images => cycle_interval(state), // 't' for time
            
            // Output target cycle / fps cap / manual refresh — global.

            KeyCode::Char('o') => cycle_output(state, 1),
            KeyCode::Char('f') => state.fps_idx = (state.fps_idx + 1) % FPS_OPTS.len(),
            KeyCode::Char('r') => match query_daemon() {
                Ok(map) => { state.assignments = map; state.daemon_ok = true; state.status = "connected".into(); }
                Err(e) => { state.daemon_ok = false; state.status = format!("daemon offline: {e}"); }
            },

            _ => {}
        }
    }
}

/// Keys while the inline path prompt is open. Enter submits, Esc cancels back
/// to normal mode; anything else edits the buffer (spaces included).
fn handle_prompt_key(state: &mut AppState, code: KeyCode) {
    match code {
        KeyCode::Esc => { state.prompt = None; }
        KeyCode::Enter => submit_prompt(state),
        KeyCode::Backspace => { if let Some(p) = &mut state.prompt { p.buf.pop(); } }
        KeyCode::Char(c) => { if let Some(p) = &mut state.prompt { p.buf.push(c); } }
        _ => {}
    }
}

fn submit_prompt(state: &mut AppState) {
    let Some(prompt) = state.prompt.take() else { return };
    let p = prompt.buf.trim().to_string();

    if prompt.add_source {
        // Register a wallpaper source folder (recursively scanned).
        if p.is_empty() {
            return;
        }
        let expanded = blackwall_core::config::expand_tilde(&p);
        if !expanded.is_dir() {
            state.prompt = Some(Prompt { add_source: true, buf: prompt.buf });
            state.status = format!("not a directory: {p}");
            return;
        }
        match state.add_source(expanded) {
            Ok(()) => {}
            Err(e) => {
                state.prompt = Some(Prompt { add_source: true, buf: prompt.buf });
                state.status = e;
            }
        }
        return;
    }

    // Legacy free-form assign: "<path> [scaling[:anchor]]" — same JSON the CLI
    // sends. Paths with spaces are not supported here (use the CLI for those).
    if p.is_empty() {
        return;
    }
    let mut parts = p.splitn(2, char::is_whitespace);
    let path_tok = parts.next().unwrap_or("").to_string();
    let fit_tok = parts.next().map(str::trim).filter(|t| !t.is_empty());
    let (scaling, anchor) = match fit_tok {
        Some(spec) => {
            let (sc, an) = spec.split_once(':').unwrap_or((spec, ""));
            if !blackwall_core::images::Scaling::NAMES.contains(&sc.to_ascii_lowercase().as_str()) {
                state.status = format!("unknown scaling '{sc}'");
                return;
            }
            let an_norm = an.to_ascii_lowercase();
            if !an.is_empty() && !blackwall_core::images::Anchor::NAMES.contains(&an_norm.as_str()) {
                state.status = format!("unknown anchor '{an}'");
                return;
            }
            (Some(sc.to_ascii_lowercase()), if an.is_empty() { None } else { Some(an_norm) })
        }
        None => (None, None),
    };
    let expanded = blackwall_core::config::expand_tilde(&path_tok);
    if expanded.is_file() {
        apply(
            state,
            &format!(
                "{{\"kind\":\"image\",\"path\":{},\"scaling\":{},\"anchor\":{}}}",
                serde_json::Value::String(expanded.display().to_string()),
                match &scaling { Some(v) => serde_json::json!(v), None => serde_json::Value::Null },
                match &anchor { Some(v) => serde_json::json!(v), None => serde_json::Value::Null },
            ),
        );
    } else if expanded.is_dir() {
        // Directory => slideshow (default 30-minute rotation).
        apply(
            state,
            &format!(
                "{{\"kind\":\"folder\",\"dir\":{},\"interval_secs\":{}}}",
                serde_json::Value::String(expanded.display().to_string()),
                blackwall_core::config::Assignment::DEFAULT_SLIDESHOW_SECS
            ),
        );
    } else {
        state.status = format!("not a file or folder: {p}");
    }
}

// ----------------------------------------------------------------- apply -----

/// Apply the highlighted Images-section entry to the selected output:
/// source folder => slideshow (default interval); image => plain wallpaper.
fn apply_entry(state: &mut AppState) {
    match state.items.get(state.image_sel).cloned() {
        Some(ImageItem::Source(dir)) => {
            // Use current interval setting for folders.
            let interval_secs = (state.sel_interval_mins as u64) * 60;
            
            apply(
                state,
                &format!(
                    "{{\"kind\":\"folder\",\"dir\":{},\"interval_secs\":{}}}",
                    serde_json::Value::String(dir.display().to_string()),
                    interval_secs
                ),
            );
        }
        Some(ImageItem::Image(p)) => {
            // Include scaling and anchor settings.
            let scaling = SCALING_OPTS[state.sel_scaling_idx];
            let anchor = ANCHOR_OPTS[state.sel_anchor_idx];
            
            apply(state, &format!(
                "{{\"kind\":\"image\",\"path\":{},\"scaling\":{},\"anchor\":{}}}",
                serde_json::Value::String(p.display().to_string()),
                serde_json::json!(scaling),
                serde_json::json!(anchor)
            ));
        }
        None => state.status = "no sources yet — press - to add a wallpaper folder".into(),
    }
}

/// Apply the selected effect (with current slider values) to the target output.
fn apply_effect(state: &mut AppState) {
    if let Some(eff) = effects::all().get(state.sel_effect) {
        state.params_dirty_at = None; // an explicit apply supersedes the debounce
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
/// user pauses (see `flush_params_debounce`).
fn send_params(state: &mut AppState, dir: f32) {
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
fn flush_params_debounce(state: &mut AppState) {
    let Some(dirty) = state.params_dirty_at else { return };
    if dirty.elapsed() >= PARAM_DEBOUNCE {
        state.params_dirty_at = None;
        apply_effect(state);
    }
}

// ---------------------------------------------------------------- image settings ---

/// Cycle through scaling modes and persist to config.
fn cycle_scaling(state: &mut AppState) {
    state.sel_scaling_idx = (state.sel_scaling_idx + 1) % SCALING_OPTS.len();
    let new_val = SCALING_OPTS[state.sel_scaling_idx].to_string();
    
    if state.cfg.image_scaling != new_val {
        state.cfg.image_scaling = new_val.clone();
        // Persist to config.toml so choice sticks across restarts.
        match state.cfg.save() {
            Ok(()) => state.status = format!("scaling set to {new_val}"),
            Err(e) => state.status = format!("scaling changed but write failed: {e}"),
        }
    } else {
        state.status = format!("scaling: {}", SCALING_OPTS[state.sel_scaling_idx]);
    }
}

/// Cycle through anchor points and persist to config.
fn cycle_anchor(state: &mut AppState) {
    state.sel_anchor_idx = (state.sel_anchor_idx + 1) % ANCHOR_OPTS.len();
    let new_val = ANCHOR_OPTS[state.sel_anchor_idx].to_string();
    
    if state.cfg.image_anchor != new_val {
        state.cfg.image_anchor = new_val.clone();
        // Persist to config.toml so choice sticks across restarts.
        match state.cfg.save() {
            Ok(()) => state.status = format!("anchor set to {new_val}"),
            Err(e) => state.status = format!("anchor changed but write failed: {e}"),
        }
    } else {
        state.status = format!("anchor: {}", ANCHOR_OPTS[state.sel_anchor_idx]);
    }
}

/// Cycle through slideshow intervals (only relevant for folder sources).
fn cycle_interval(state: &mut AppState) {
    // Common interval options in minutes.
    const INTERVALS_MINS: [u32; 7] = [5, 10, 15, 20, 30, 45, 60];
    
    let cur_idx = match INTERVALS_MINS.iter().position(|&m| m == state.sel_interval_mins) {
        Some(i) => i,
        None => 4, // default to 30 if not found
    };
    let next_idx = (cur_idx + 1) % INTERVALS_MINS.len();
    state.sel_interval_mins = INTERVALS_MINS[next_idx];
    
    state.status = format!("slideshow interval: {}m", state.sel_interval_mins);
}

// ------------------------------------------------------------------- ui ------

fn ui(f: &mut Frame, state: &mut AppState) {
    f.render_widget(Clear, f.area());

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Min(3), Constraint::Length(3)])
        .split(f.area());

    render_tab_bar(f, rows[0], state);

    match state.focus.section() {
        0 => render_effects_section(f, rows[1], state),
        1 => render_images_section(f, rows[1], state),
        2 => render_settings(f, rows[1], state),
        _ => render_outputs_section(f, rows[1], state),
    }

    render_footer(f, rows[2], state);
}

fn render_tab_bar(f: &mut Frame, area: Rect, state: &AppState) {
    let mut spans = vec![Span::styled(" blackwall ", Style::default().fg(Color::DarkGray))];
    for (i, name) in SECTION_NAMES.iter().enumerate() {
        if i > 0 {
            spans.push(Span::styled(" │ ", Style::default().fg(Color::DarkGray)));
        }
        let active = state.focus.section() == i;
        spans.push(Span::styled(
            format!("{}{}", if active { "▶ " } else { "  " }, name),
            if active {
                Style::default().fg(Color::White).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::DarkGray)
            },
        ));
    }
    f.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn panel_border<'a>(title: &'a str, focused: bool) -> Block<'a> {
    let style = if focused {
        Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::DarkGray)
    };
    Block::default().borders(Borders::ALL).border_style(style).title(format!(" {title} "))
}

// ----- Effects ------

fn render_effects_section(f: &mut Frame, area: Rect, state: &mut AppState) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(38), Constraint::Percentage(62)])
        .split(area);
    render_effect_list(f, cols[0], state);
    render_params_panel(f, cols[1], state);
}

fn render_effect_list(f: &mut Frame, area: Rect, state: &mut AppState) {
    let all = effects::all();
    let inner_h = area.height.saturating_sub(2) as usize;
    state.top_effects = scroll_offset(clamp_cursor(state.sel_effect, all.len()), state.top_effects, all.len(), inner_h.max(1));

    let mut lines = Vec::new();
    for (i, e) in all.iter().enumerate() {
        if i < state.top_effects || lines.len() as u16 >= area.height.saturating_sub(2) {
            continue;
        }
        let selected = clamp_cursor(state.sel_effect, all.len()) == i;
        let running = matches!(state.current_assign(), Some(Assign::Effect { id }) if id == &e.id);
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

    let para = Paragraph::new(lines).block(
        panel_border(" effects ", state.focus == Focus::EffectList)
            .title_bottom(Line::from(Span::styled(" Enter apply  Tab sliders ", Style::default().fg(Color::DarkGray)))),
    );
    f.render_widget(para, area);
}

fn render_params_panel(f: &mut Frame, area: Rect, state: &mut AppState) {
    let Some(eff) = effects::all().get(state.sel_effect) else { return };
    let rows = param_row_count(state.sel_effect);
    let inner_h = area.height.saturating_sub(2) as usize;
    state.top_params = scroll_offset(clamp_cursor(state.details_row, rows), state.top_params, rows, inner_h.max(1));

    let mut lines = Vec::new();
    for r in state.top_params..rows {
        if r == 0 {
            // Description row doubles as the system-name field: every effect's CLI
            // id (`effect:<id>`) is shown here — render-only, so no shader file or
            // effects registry needs touching. Gray label + cyan value matches the
            // settings/params styling. Still exactly one logical row (row 0), so
            // slider indexing below is unaffected.
            lines.push(Line::from(vec![
                Span::styled(eff.description.to_string(), Style::default().italic()),
                Span::raw("  "),
                Span::styled("effect:", Style::default().fg(Color::DarkGray)),
                Span::styled(eff.id.to_string(), Style::default().fg(Color::Cyan)),
            ]));
            continue;
        }
        let pi = r - 1;
        let Some(p) = eff.params.get(pi) else { break };
        let v = state.params.get(pi).copied().unwrap_or(p.def);
        let ratio = if p.max > p.min { ((v - p.min) / (p.max - p.min)).clamp(0.0, 1.0) } else { 0.5 };
        let bar_w = area.width.saturating_sub(26) as usize; // never negative
        let filled = ((ratio * bar_w as f32).round() as usize).min(bar_w);

        let selected = state.focus == Focus::Params && clamp_cursor(state.details_row, rows) == r;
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
        panel_border(&title, state.focus == Focus::Params)
            .title_bottom(Line::from(Span::styled(" ←→ adjust (live)  Enter apply ", Style::default().fg(Color::DarkGray)))),
    );
    f.render_widget(para, area);
}

// ----- Images ------

fn render_images_section(f: &mut Frame, area: Rect, state: &mut AppState) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(45), Constraint::Percentage(55)])
        .split(area);
    render_images_list(f, cols[0], state);
    if state.prompt.is_some() {
        render_prompt(f, cols[1], state);
    } else {
        render_preview(f, cols[1], state);
    }
}

fn render_images_list(f: &mut Frame, area: Rect, state: &mut AppState) {
    let inner_h = area.height.saturating_sub(2) as usize;
    state.top_images = scroll_offset(clamp_cursor(state.image_sel, state.items.len()), state.top_images, state.items.len(), inner_h.max(1));

    let mut lines = Vec::new();
    if state.items.is_empty() {
        lines.push(Line::from(Span::styled("no wallpaper sources yet", Style::default().dim())));
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled("press - to add a folder", Style::default().dim())));
        lines.push(Line::from(Span::styled("(scanned recursively, remembered across restarts)", Style::default().dim())));
    } else {
        let cur = state.current_assign();
        for i in state.top_images..state.items.len() {
            if lines.len() as u16 >= area.height.saturating_sub(2) {
                break;
            }
            let selected = clamp_cursor(state.image_sel, state.items.len()) == i && state.focus == Focus::Images;
            let label = state.labels.get(i).cloned().unwrap_or_default();
            let marker = if selected { "▶ " } else { "  " };
            match &state.items[i] {
                ImageItem::Source(dir) => {
                    let running = matches!(cur, Some(Assign::Folder { dir: d, .. }) if d == &dir.display().to_string());
                    let n = state.counts.get(i).copied().unwrap_or(0);
                    let missing = !dir.is_dir();
                    lines.push(Line::from(vec![
                        Span::styled(marker, Style::default().fg(Color::Cyan)),
                        Span::styled(
                            label.clone(),
                            if selected || running { Style::default().add_modifier(Modifier::BOLD) } else { Style::default() },
                        ),
                        Span::styled(if missing { "  ⚠ missing".to_string() } else { format!("  ({n} imgs)") }, Style::default().dim()),
                        Span::styled(if running { " ●" } else { "" }, Style::default().fg(Color::Green)),
                    ]));
                }
                ImageItem::Image(p) => {
                    let running = matches!(cur, Some(Assign::Image { path }) if path == &p.display().to_string());
                    lines.push(Line::from(vec![
                        Span::styled(format!("{marker}  "), Style::default()),
                        Span::styled(
                            label.clone(),
                            if selected || running { Style::default().add_modifier(Modifier::BOLD) } else { Style::default() },
                        ),
                        Span::styled(if running { " ●" } else { "" }, Style::default().fg(Color::Green)),
                    ]));
                }
            }
        }
    }

    let title = match state.items.is_empty() {
        true => " images ".to_string(),
        false => format!(" images  ({} sources) ", state.cfg.image_dirs.len()),
    };
    
    // Build a status line showing current image settings when relevant items are selected.
    let mut settings_hint = vec![Span::styled(" Enter apply", Style::default())];
    if !state.items.is_empty() && matches!(state.items.get(clamp_cursor(state.image_sel, state.items.len())), Some(ImageItem::Image(_))) {
        settings_hint.push(Span::raw(" | "));
        settings_hint.push(Span::styled(format!("scaling: {}", SCALING_OPTS[state.sel_scaling_idx]), Style::default().fg(Color::Cyan)));
        settings_hint.push(Span::raw("  "));
        settings_hint.push(Span::styled(format!("anchor: {}", ANCHOR_OPTS[state.sel_anchor_idx]), Style::default().fg(Color::Yellow)));
        settings_hint.push(Span::styled(" (s/a cycle)", Style::default().dim()));
    } else if !state.items.is_empty() && matches!(state.items.get(clamp_cursor(state.image_sel, state.items.len())), Some(ImageItem::Source(_))) {
        settings_hint.push(Span::raw(" | "));
        settings_hint.push(Span::styled(format!("interval: {}m", state.sel_interval_mins), Style::default().fg(Color::Magenta)));
        settings_hint.push(Span::styled(" (t cycle)", Style::default().dim()));
    }
    
    let para = Paragraph::new(lines).block(
        panel_border(&title, state.focus == Focus::Images)
            .title_bottom(Line::from(settings_hint)),
    );
    f.render_widget(para, area);
}

fn render_prompt(f: &mut Frame, area: Rect, state: &AppState) {
    let Some(p) = &state.prompt else { return };
    let (title, hint) = if p.add_source {
        (" add wallpaper source ", "folder path — Enter adds it (~ expands), Esc cancels")
    } else {
        (" image / folder path ", "<path> [scaling[:anchor]] — Enter applies, Esc cancels")
    };
    let para = Paragraph::new(vec![
        Line::from(Span::styled(hint, Style::default().dim())),
        Line::from(""),
        Line::from(format!("{}▏", p.buf)),
    ])
    .block(panel_border(title, true));
    f.render_widget(para, area);
}

fn preview_border<'a>(state: &AppState, label: &'a str) -> Block<'a> {
    panel_border(label, state.focus == Focus::Images)
}

fn render_preview(f: &mut Frame, area: Rect, state: &mut AppState) {
    // Folder entries get a text card; images get the graphics preview (or its
    // text fallback). Selection change / resize invalidates via path + dims.
    let Some(item) = state.items.get(state.image_sel).cloned() else {
        let hint = if state.cfg.image_dirs.is_empty() { "add a source folder with -" } else { "select an entry to preview" };
        let para = Paragraph::new(Line::from(Span::styled(hint, Style::default().dim())))
            .block(preview_border(state, " preview "));
        f.render_widget(para, area);
        return;
    };

    if let ImageItem::Source(dir) = &item {
        let i = clamp_cursor(state.image_sel, state.items.len());
        let n = state.counts.get(i).copied().unwrap_or(0);
        let secs = blackwall_core::config::Assignment::DEFAULT_SLIDESHOW_SECS;
        let mut lines = vec![
            Line::from(Span::styled(dir.display().to_string(), Style::default().add_modifier(Modifier::BOLD))),
            Line::from(""),
            Line::from(format!("{n} images found (recursive scan)")),
            Line::from(format!("Enter: slideshow on target, every {}m", (secs + 29) / 60)),
        ];
        if !dir.is_dir() {
            lines.push(Line::from(Span::styled("folder missing on disk — Del removes it from the list", Style::default().fg(Color::Red))));
        }
        let para = Paragraph::new(lines).wrap(Wrap { trim: false }).block(preview_border(state, " source "));
        f.render_widget(para, area);
        return;
    }

    let path = match &item { ImageItem::Image(p) => p.clone(), _ => return };
    let label = state.labels.get(state.image_sel).cloned().unwrap_or_else(|| path.display().to_string());

    if state.preview_path.as_deref() != Some(path.as_path()) {
        state.preview = None;
        state.preview_note = None;
        state.preview_path = Some(path.clone());
    }

    // Decode once per selection (cached); powers both the graphics info line
    // and the no-protocol text fallback.
    let decoded = file_info(&path).ok();

    if !state.has_graphics {
        // Text fallback: dimensions + full path, or the cached decode failure.
        let detail = match decoded {
            Some(info) => info,
            None => state
                .preview_note
                .as_ref()
                .filter(|(p, _)| p == &path)
                .map(|(_, m)| format!("preview unavailable: {m}"))
                .unwrap_or_else(|| "could not decode image".into()),
        };
        let lines = vec![
            Line::from(Span::styled(path.display().to_string(), Style::default().add_modifier(Modifier::BOLD))),
            Line::from(""),
            Line::from(Span::styled(detail, Style::default().dim())),
            Line::from(Span::styled("Enter: wallpaper on target output", Style::default().dim())),
        ];
        let para = Paragraph::new(lines).wrap(Wrap { trim: false }).block(preview_border(state, " preview "));
        f.render_widget(para, area);
        return;
    }

    // Graphics mode: build once per selection, rebuild when the panel dims change.
    if state.preview.is_none() && !matches!(&state.preview_note, Some((p, _)) if p == &path) {
        match build_preview(&path, inner_of(area)) {
            Ok(pd) => state.preview = Some(pd),
            Err(e) => state.preview_note = Some((path.clone(), e)),
        }
    }
    if let Some(data) = state.preview.as_mut() {
        if data.built_for != (inner_of(area).width, inner_of(area).height) {
            match build_preview(&path, inner_of(area)) {
                Ok(pd) => *data = pd,
                Err(e) => {
                    state.preview_note = Some((path.clone(), e));
                    state.preview = None;
                }
            }
        }
    }

    match &state.preview {
        None => {
            let msg = state
                .preview_note
                .as_ref()
                .filter(|(p, _)| p == &path)
                .map(|(_, m)| format!("preview unavailable: {m}"))
                .unwrap_or_else(|| "preview unavailable".into());
            let title = format!(" {label} ");
            let para = Paragraph::new(Line::from(Span::styled(format!("{msg} — {}", path.display()), Style::default().dim())))
                .wrap(Wrap { trim: false })
                .block(preview_border(state, &title));
            f.render_widget(para, area);
        }
        Some(data) => {
            let title = format!(" {label} ");
            let block = preview_border(state, &title);
            let inner = block.inner(area);
            
            // Render the image filling as much of the available space as possible.
            // Reserve 2 rows at bottom only if we have info text to display there.
            let img_height = if !data.info.is_empty() { 
                inner.height.saturating_sub(2) 
            } else { 
                inner.height 
            };
            
            f.render_widget(&block, area);
            use ratatui_image::Image as RatatuiImageWidget;
            
            // Clip into the frame so a shrunken terminal can never produce out-of-bounds render math.
            if let Some(r) = clip_rect(Rect { x: inner.x, y: inner.y, width: inner.width.max(1), height: img_height.max(1) }, area) {
                f.render_widget(RatatuiImageWidget::new(&data.protocol), r);
            }
            
            // Display info line if present (at bottom).
            if !data.info.is_empty() {
                if let Some(r) = clip_rect(Rect { x: inner.x, y: inner.y + img_height, width: inner.width.max(1), height: 1 }, area) {
                    f.render_widget(Paragraph::new(Line::from(Span::styled(&data.info, Style::default().dim()))), r);
                }
            }
        }
    }
}

/// Panel interior for preview building (border box inset by one).
fn inner_of(area: Rect) -> Rect {
    Rect {
        x: area.x.saturating_add(1),
        y: area.y.saturating_add(1),
        width: area.width.saturating_sub(2),
        height: area.height.saturating_sub(2),
    }
}

/// Dimensions line for an image file (decode only — no protocol encoding).
fn file_info(path: &Path) -> Result<String, String> {
    // Use lightweight decoder: just frame 0, prevents UI freezes on large animations.
    let frames = blackwall_core::images::decode_first_frame_only(path).map_err(|e| e.to_string())?;
    Ok(frames_line(&frames))
}

fn frames_line(frames: &blackwall_core::images::ImageFrames) -> String {
    if frames.frame_count > 1 {
        let total_s: f64 = frames.durations_ms.iter().sum::<u32>() as f64 / 1000.0;
        format!("{}x{} · {} frames · {:.1}s loop", frames.width, frames.height, frames.frame_count, total_s)
    } else {
        format!("{}x{}", frames.width, frames.height)
    }
}

/// Decode frame 0 of an image file and encode it for the terminal's protocol.
fn build_preview(path: &Path, area: Rect) -> Result<PreviewData, String> {
    // Use lightweight first-frame decoder to keep UI responsive even with large animations.
    let frames = blackwall_core::images::decode_first_frame_only(path).map_err(|e| e.to_string())?;
    let info = frames_line(&frames);

    let rgba = image::RgbaImage::from_raw(frames.width, frames.height, frames.rgba[..frames.width as usize * frames.height as usize * 4].to_vec())
        .ok_or_else(|| "frame buffer size mismatch".to_string())?;
    let dyn_img = image::DynamicImage::ImageRgba8(rgba);

    let picker = ratatui_image::picker::Picker::from_query_stdio().map_err(|e| e.to_string())?;
    
    // Target the full available cell grid area (minus border), letting ratatui-image handle proper scaling.
    let size = ratatui::layout::Size::new(area.width, area.height);

    // Resize::Fit(None) maintains aspect ratio while filling as much of the target as possible.
    let protocol = picker.new_protocol(dyn_img, size, ratatui_image::Resize::Fit(None)).map_err(|e| e.to_string())?;
    Ok(PreviewData { protocol, built_for: (area.width, area.height), info })
}

// ----- Settings ------

fn render_settings(f: &mut Frame, area: Rect, state: &mut AppState) {
    let n_images = state.items.iter().filter(|it| matches!(it, ImageItem::Image(_))).count();
    let cfg_path = blackwall_core::config::config_path();
    let state_path = blackwall_core::config::state_path();

    let row = |k: &str, v: String| {
        Line::from(vec![
            Span::styled(format!("{k:<10}"), Style::default().fg(Color::DarkGray)),
            Span::raw(v),
        ])
    };
    let yesno = |b: bool| if b { "exists".to_string() } else { "missing (will be created)".into() };

    let lines = vec![
        row("version", env!("CARGO_PKG_VERSION").to_string()),
        row(
            "daemon",
            format!(
                "{} — {}",
                if state.daemon_ok { "connected" } else { "offline" },
                state.status
            ),
        ),
        row("config", format!("{}  ({})", cfg_path.display(), yesno(cfg_path.exists()))),
        row("state", format!("{}  (written by the daemon, never by this TUI)", state_path.display())),
        Line::from(""),
        row(
            "sources",
            format!(
                "{} folder(s) · {n_images} image(s) indexed — png/jpg/jpeg/gif/webp/bmp, scanned recursively",
                state.cfg.image_dirs.len()
            ),
        ),
        row("legacy", format!("wallpapers_dir = {} (superseded by sources)", state.cfg.wallpapers_dir.display())),
        Line::from(""),
        row(
            "target",
            state.selected_output().unwrap_or("(no outputs)").to_string(),
        ),
        row(
            "fps cap",
            format!("{}  (f cycles; 0 = compositor vsync)", match FPS_OPTS[state.fps_idx] { 0 => "vsync".to_string(), v => format!("{v}") }),
        ),
        row("terminal", format!("{}x{} cells — full redraw on resize", area.width, area.height)),
    ];

    let para = Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .block(panel_border(" settings ", state.focus == Focus::Settings));
    f.render_widget(para, area);
}

// ----- Outputs ------

fn render_outputs_section(f: &mut Frame, area: Rect, state: &AppState) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(40), Constraint::Percentage(60)])
        .split(area);

    let mut lines = Vec::new();
    if state.outputs.is_empty() {
        lines.push(Line::from(Span::styled("no outputs detected", Style::default().dim())));
    }
    for (i, (name, w, h)) in state.outputs.iter().enumerate() {
        let selected = clamp_cursor(state.sel_output, state.outputs.len()) == i;
        let marker = if selected { "▶ " } else { "  " };
        lines.push(Line::from(vec![
            Span::styled(marker, Style::default().fg(Color::Cyan)),
            Span::styled(name.to_string(), if selected { Style::default().add_modifier(Modifier::BOLD) } else { Style::default() }),
            Span::styled(format!("  {w}x{h}"), Style::default().dim()),
        ]));
    }
    let para = Paragraph::new(lines).block(
        panel_border(" outputs ", state.focus == Focus::Outputs)
            .title_bottom(Line::from(Span::styled(" ↑↓ pick target  o cycle ", Style::default().fg(Color::DarkGray)))),
    );
    f.render_widget(para, cols[0]);

    // Detail card for the selected output.
    let mut detail = vec![Line::from("")];
    if let Some((name, w, h)) = state.outputs.get(clamp_cursor(state.sel_output, state.outputs.len())) {
        detail = vec![
            Line::from(Span::styled(name.clone(), Style::default().add_modifier(Modifier::BOLD))),
            Line::from(format!("{w}x{h} physical pixels")),
            Line::from(""),
            Line::from(format!("now: {}", state.assign_for(name))),
            Line::from(Span::styled("applies from Effects/Images land here", Style::default().dim())),
        ];
    } else {
        detail[0] = Line::from(Span::styled("(no outputs)", Style::default().dim()));
    }
    let para = Paragraph::new(detail).block(panel_border(" target ", false));
    f.render_widget(para, cols[1]);
}

fn render_footer(f: &mut Frame, area: Rect, state: &AppState) {
    let fps = FPS_OPTS[state.fps_idx.min(FPS_OPTS.len() - 1)];
    let status_color = if state.daemon_ok { Color::Green } else { Color::Red };

    let hint = match state.focus {
        Focus::EffectList => "Enter apply effect",
        Focus::Params => "←→ adjust (live) · Enter apply",
        Focus::Images => "- add source · Del remove · i path · s/a/t settings · Enter apply",
        Focus::Settings => "",
        Focus::Outputs => "↑↓ pick target output",
    };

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
            format!(" │ Tab sections  ↑↓ move  q quit{hint}"),
            Style::default().dim(),
        ),
    ]);
    let para = Paragraph::new(line).alignment(Alignment::Left).block(Block::default().borders(Borders::ALL));
    f.render_widget(para, area);
}

// ------------------------------------------------------------------ tests ----

#[cfg(test)]
mod tests {
    use super::{sources::scratch, *};

    #[test]
    fn focus_ring_cycles() {
        let mut f = Focus::EffectList;
        for expected in [Focus::Params, Focus::Images, Focus::Settings, Focus::Outputs, Focus::EffectList] {
            f = f.next();
            assert_eq!(f, expected); // full ring wraps back to the start
        }
        assert_eq!(Focus::EffectList.prev(), Focus::Outputs); // Shift+Tab wraps too
        assert_eq!(Focus::Params.prev(), Focus::EffectList);
        assert_eq!(Focus::Settings.section(), 2);
        assert_eq!(SECTION_NAMES[Focus::Outputs.section()], "Outputs");
    }

    /// Smoke-test the whole draw loop headlessly at pathological sizes and in
    /// every focus/prompt state: catches panics from layout math on resize.
    /// (Graphics previews are disabled — has_graphics=false — so no terminal
    /// protocol queries happen here.)
    #[test]
    fn ui_survives_tiny_and_resizing_terminals() {
        let dir = scratch("ui");
        std::fs::write(dir.join("pic.png"), b"not really a png").unwrap(); // decode may fail; must not panic
        let mut state = test_state();
        state.cfg.image_dirs = vec![dir.clone()];
        state.rebuild_items();

        use ratatui::{backend::TestBackend, Terminal};
        for &(w, h) in &[(3u16, 2u16), (8, 4), (20, 8), (40, 12), (120, 30), (5, 25)] {
            let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
            for focus in FOCUS_ORDER {
                state.focus = focus;
                term.draw(|f| ui(f, &mut state)).unwrap();
            }
            // prompt open + entries selected (preview path exercised)
            state.prompt = Some(Prompt { add_source: true, buf: "~/Pic".into() });
            term.draw(|f| ui(f, &mut state)).unwrap();
            state.prompt = None;
            if !state.items.is_empty() {
                state.image_sel = 0; // folder row
                term.draw(|f| ui(f, &mut state)).unwrap();
                if let Some(last) = state.items.len().checked_sub(1) {
                    state.image_sel = last; // image row (text fallback preview)
                }
                for _ in 0..3 {
                    // simulate resize churn: clamp + redraw at each step
                    state.clamp_after_resize();
                    term.draw(|f| ui(f, &mut state)).unwrap();
                }
            }
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Offline AppState for draw tests — no daemon socket, no wayland, no tty.
    fn test_state() -> AppState {
        let mut assignments = std::collections::HashMap::new();
        assignments.insert("DP-1".to_string(), Assign::Effect { id: "aurora".into() });
        AppState {
            cfg: Config::default(),
            focus: Focus::EffectList,
            sel_effect: 0,
            params: vec![0.0; 8],
            params_dirty_at: None,
            details_row: 0,
            top_effects: 0,
            top_params: 0,
            items: Vec::new(),
            labels: Vec::new(),
            counts: Vec::new(),
            image_sel: 0,
            top_images: 0,
            prompt: None,
            
            sel_scaling_idx: 0,      // cover (default)
            sel_anchor_idx: 0,       // middle (default)  
            sel_interval_mins: 30,   // default slideshow interval
            
            outputs: vec![("DP-1".into(), 2560, 1440)],
            assignments,
            sel_output: 0,
            fps_idx: 5,
            daemon_ok: false,
            status: "offline (test)".into(),
            last_refresh: Instant::now(),
            has_graphics: false,
            preview_path: None,
            preview: None,
            preview_note: None,
        }
    }

    /// Every effect shows its system name (`effect:<id>`) exactly once in the
    /// details pane — and nowhere else on screen. Renders via TestBackend for
    /// every registered effect, so new effects are covered automatically.
    #[test]
    fn every_effect_shows_its_system_name_exactly_once() {
        use ratatui::{backend::TestBackend, Terminal};
        let mut state = test_state();
        state.focus = Focus::Params; // renders the Effects section incl. details pane
        for (i, eff) in effects::all().iter().enumerate() {
            state.sel_effect = i;
            state.params = vec![0.0; 16]; // generous slot count for any effect's params
            let mut term = Terminal::new(TestBackend::new(400, 30)).unwrap();
            term.draw(|f| ui(f, &mut state)).unwrap();
            let buf = term.backend().buffer();
            let text: String = (0..buf.area.height)
                .map(|y| {
                    (0..buf.area.width)
                        .map(|x| buf[(x, y)].symbol())
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
                .join("\n");
            let needle = format!("effect:{}", eff.id);
            assert_eq!(
                text.matches("effect:").count(),
                1,
                "{}: expected exactly one system name, got {}",
                eff.name,
                text.matches("effect:").count()
            );
            assert!(text.contains(&needle), "{}: details pane is missing {needle}", eff.name);
        }
    }

    #[test]
    fn settings_and_footer_render_with_no_outputs() {
        // Degenerate case the resize audit cares about: everything empty.
        let mut state = test_state();
        state.outputs.clear();
        state.sel_output = 3; // stale index into an empty vec
        use ratatui::{backend::TestBackend, Terminal};
        let mut term = Terminal::new(TestBackend::new(30, 10)).unwrap();
        for focus in FOCUS_ORDER {
            state.focus = focus;
            term.draw(|f| ui(f, &mut state)).unwrap();
        }
    }

    #[test]
    fn resize_clamps_stale_indices() {
        let dir = scratch("clamp");
        std::fs::write(dir.join("only.png"), b"x").unwrap();
        let mut state = test_state();
        state.cfg.image_dirs = vec![dir.clone()];
        state.rebuild_items();
        // Stale cursors as if the lists had shrunk.
        state.image_sel = 99;
        state.sel_effect = 50;
        state.details_row = 42;
        state.top_images = 30;
        state.clamp_after_resize();
        assert!(state.image_sel < state.items.len());
        assert!(state.preview.is_none()); // dropped for rebuild at new dims
        std::fs::remove_dir_all(&dir).ok();
    }
}

fn describe_sort(mode: &str) -> &'static str {
    match mode {
        "name" => "alphabetical ascending",
        "name_desc" => "alphabetical descending", 
        "date_asc" => "oldest first",
        "date_desc" => "newest first",
        "size_asc" => "smallest first",
        "size_desc" => "largest first",
        _ => mode,
    }
}
