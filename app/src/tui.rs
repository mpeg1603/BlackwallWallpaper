//! `blackwall tui` — interactive effect switcher + per-output control via daemon.
//!
//! Connects to running daemon over Unix domain socket; sends JSON commands for
//! set/query/stop operations on individual outputs. Displays preview images inline
//! when terminal supports graphics protocols (kitty/sixel/iTerm2).

use std::env;
use std::io::{self, BufRead, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind},
    execute, queue,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{
    backend::CrosstermBackend,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, List, ListItem, Paragraph},
    Frame, Terminal,
};

use ratatui_image::{picker::Picker, Image as RatatuiImage}; // For inline image rendering.

const FPS_OPTS: [u32; 7] = [144, 120, 100, 60, 50, 30, 0];
const WALLPAPER_DIR: &str = "/tmp/opencode/imgtest"; // Test assets location for now.

pub fn run(initial_effect: &str) -> Result<(), String> {
    enable_raw_mode().map_err(|e| e.to_string())?;
    
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen).map_err(|e| e.to_string())?;
    
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    // Detect graphics protocol from environment.
    let _protocol_type = detect_graphics_protocol();
    
    // Load state: effects + outputs via daemon socket query.
    let mut app_state = AppState::new(initial_effect)?;

    loop {
        if app_state.dirty {
            terminal.draw(|f| ui(f, &app_state)).map_err(|e| e.to_string())?;
            app_state.dirty = false;
        }

        if !event::poll(Duration::from_millis(80)).map_err(|e| e.to_string())? { continue; }
        
        let Event::Key(key) = event::read().map_err(|e| e.to_string())? else { continue };
        if key.kind != KeyEventKind::Press { continue; }

        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => break,
            
            // Tab cycles focus between effects list and output selector.
            KeyCode::Tab => { app_state.focus = (app_state.focus + 1) % 2; app_state.dirty = true; }

            // Up/Down navigate within current context.
            KeyCode::Up | KeyCode::Char('k') => {
                match app_state.focus {
                    0 => app_state.scroll_up(), // Effects list scroll up
                    _ => app_state.cycle_output_prev(), // Previous output
                }
                app_state.dirty = true;
            }
            KeyCode::Down | KeyCode::Char('j') => {
                match app_state.focus {
                    0 => app_state.scroll_down(), // Effects list scroll down
                    _ => app_state.cycle_output_next(), // Next output
                }
                app_state.dirty = true;
            }

            // Left/Right adjust effect selection.
            KeyCode::Left | KeyCode::Char('h') if app_state.focus == 0 => {
                app_state.select_prev_effect(); app_state.dirty = true;
            }
            KeyCode::Right | KeyCode::Char('l') if app_state.focus == 0 => {
                app_state.select_next_effect(); app_state.dirty = true;
            }

            // 'm' cycles monitor target (Option A: separate selector).
            KeyCode::Char('m') => {
                if !app_state.outputs.is_empty() { app_state.cycle_output_next(); app_state.dirty = true; }
            }

            // Enter applies current effect to selected output.
            KeyCode::Enter => {
                if let Some(output_name) = app_state.selected_output_name() {
                    let eff_id = &app_state.effects[app_state.sel_effect].id;
                    match send_command(&format!(
                        "{{\"assignment\":{{\"kind\":\"effect\",\"id\":\"{eff_id}\",\"params\":[]}},\"target\":\"{}\"}}",
                        output_name
                    )) {
                        Ok(response) => { eprintln!("Applied: {}", response.trim()); }
                        Err(e) => eprintln!("Command failed: {e}"),
                    };
                    // Refresh state after apply.
                    std::thread::sleep(Duration::from_millis(100));
                    app_state.refresh().ok();
                    app_state.dirty = true;
                }
            }

            _ => {}
        }
    }

    let _ = disable_raw_mode();
    let _ = execute!(terminal.backend_mut(), LeaveAlternateScreen);
    
    Ok(())
}

fn detect_graphics_protocol() -> &'static str {
    if env::var("KITTY_WINDOW_ID").is_ok() { "kitty" }
    else if env::var("ITERM_SESSION_ID").is_ok() || env::var("TERM_PROGRAM") == Ok("iTerm.app".into()) { "iterm2" }
    else if term_supports_sixel() { "sixels" }
    else { "halfblocks" }
}

fn term_supports_sixel() -> bool {
    env::var("COLORTERM").map(|ct| ct == "truecolor").unwrap_or(false) 
        || env::var("TERM").map(|t| t.contains("sixel")).unwrap_or(false)
}

#[derive(Debug)]
struct EffectInfo { id: String, name: String }

#[derive(Debug)]
struct OutputInfo { name: String, res_x: u32, res_y: u32 }

struct AppState {
    effects: Vec<EffectInfo>,
    outputs: Vec<OutputInfo>,
    cur_output: usize,
    sel_effect: usize,
    focus: u8, // 0=effects list, 1=output selector
    
    fps_idx: usize,
    dirty: bool,
}

impl AppState {
    fn new(initial_effect: &str) -> Result<Self, String> {
        // Query daemon for effects and outputs.
        let effects = fetch_effects()?;
        let outputs = list_outputs()?;
        
        // Find initial effect index.
        let sel_effect = effects.iter().position(|e| e.id.eq_ignore_ascii_case(initial_effect)).unwrap_or(0);

        Ok(Self {
            effects, outputs, cur_output: 0, sel_effect, focus: 0, fps_idx: 5, dirty: true,
        })
    }

    fn selected_output_name(&self) -> Option<&str> {
        self.outputs.get(self.cur_output).map(|o| o.name.as_str())
    }

    fn scroll_up(&mut self) {}
    fn scroll_down(&mut self) {}

    fn select_prev_effect(&mut self) { if self.sel_effect > 0 { self.sel_effect -= 1; }}
    fn select_next_effect(&mut self) { if self.sel_effect + 1 < self.effects.len() { self.sel_effect += 1; }}
    
    fn cycle_output_prev(&mut self) { 
        if !self.outputs.is_empty() { self.cur_output = (self.cur_output + self.outputs.len() - 1) % self.outputs.len(); }
    }
    
    fn cycle_output_next(&mut self) { 
        if !self.outputs.is_empty() { self.cur_output = (self.cur_output + 1) % self.outputs.len(); }
    }

    fn refresh(&mut self) -> Result<(), String> { /* TODO: Re-query state from daemon */ Ok(()) }
}

fn fetch_effects() -> Result<Vec<EffectInfo>, String> {
    // Try to query daemon first.
    match send_command(r#"{"cmd":"query"}"#) {
        Ok(response) => parse_effect_response(&response)?,
        Err(_) => {
            // Fallback to static list if daemon unavailable.
            eprintln!("Warning: Daemon not available, using built-in effects");
            Ok(vec![
                EffectInfo { id: "aurora".into(), name: "Aurora Borealis".into() },
                EffectInfo { id: "retrowave".into(), name: "Retrowave Sunset".into() },
                EffectInfo { id: "blackwall".into(), name: "Cyberpunk Blackwall".into() },
            ])
        }
    }
}

fn parse_effect_response(json_str: &str) -> Result<Vec<EffectInfo>, String> {
    let parsed: serde_json::Value = serde_json::from_str(json_str)
        .map_err(|e| format!("Invalid JSON from daemon: {e}"))?;
    
    // Extract effects array.
    let arr = parsed["effects"].as_array()
        .ok_or("Response missing 'effects' field")?;
    
    let mut result = Vec::new();
    for item in arr {
        if let Some(id) = item["id"].as_str() {
            let name = item["name"].as_str().unwrap_or(id);
            result.push(EffectInfo { id: id.into(), name: name.into() });
        }
    }
    
    Ok(result)
}

fn list_outputs() -> Result<Vec<OutputInfo>, String> {
    // Query daemon for outputs.
    match send_command(r#"{"cmd":"query"}"#) {
        Ok(response) => parse_output_response(&response)?,
        Err(_) => {
            // Fallback to hardcoded defaults (will be replaced with hyprctl later).
            eprintln!("Warning: Daemon not available for outputs");
            Ok(vec![
                OutputInfo { name: "DP-3".into(), res_x: 2560, res_y: 1080 },
                OutputInfo { name: "HDMI-A-1".into(), res_x: 1080, res_y: 1920 },
            ])
        }
    }
}

fn parse_output_response(json_str: &str) -> Result<Vec<OutputInfo>, String> {
    let parsed: serde_json::Value = serde_json::from_str(json_str)
        .map_err(|e| format!("Invalid JSON from daemon: {e}"))?;
    
    // Extract outputs array.
    let arr = parsed["outputs"].as_array()
        .ok_or("Response missing 'outputs' field")?;
    
    let mut result = Vec::new();
    for item in arr {
        if let Some(name) = item["name"].as_str() {
            let res_x = item["width"].as_u64().unwrap_or(0) as u32;
            let res_y = item["height"].as_u64().unwrap_or(0) as u32;
            result.push(OutputInfo { name: name.into(), res_x, res_y });
        }
    }
    
    Ok(result)
}

fn daemon_socket_path() -> PathBuf {
    // Use XDG_RUNTIME_DIR if available.
    let runtime_dir = env::var("XDG_RUNTIME_DIR")
        .unwrap_or_else(|_| "/tmp".to_string());
    let uid = unsafe { libc::geteuid() };
    PathBuf::from(format!("{runtime_dir}/blackwall-{uid}.sock"))
}

fn send_command(json_cmd: &str) -> Result<String, String> {
    let sock_path = daemon_socket_path();
    
    // Try connecting to socket.
    let mut stream = UnixStream::connect(&sock_path)
        .map_err(|e| format!("Cannot connect to {} ({e})", sock_path.display()))?;
    
    writeln!(stream, "{json_cmd}")
        .map_err(|e| format!("Write failed: {e}"))?;
    
    // Read response (single line expected).
    let reader = stream.try_clone()
        .map_err(|_| "Socket clone failed".to_string())?;
    let mut buf_reader = std::io::BufReader::new(reader);
    
    let mut response = String::new();
    buf_reader.read_line(&mut response)
        .map_err(|e| format!("Read failed: {e}"))?;
    
    Ok(response.trim().to_string())
}

fn ui(f: &mut Frame, state: &AppState) {
    f.render_widget(Clear, f.area());

    let outer = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(6), Constraint::Length(3)])
        .split(f.area());

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(34), Constraint::Percentage(66)])
        .split(outer[0]);

    render_effects_list(f, cols[0], state);
    
    // Render image preview on right panel.
    render_image_preview(f, cols[1], state)
        .unwrap_or_else(|_| render_fallback_text(f, cols[1]));

    render_footer(f, outer[1], state);
}

fn render_effects_list(f: &mut Frame, area: ratatui::layout::Rect, state: &AppState) {
    let items: Vec<ListItem> = state.effects.iter().enumerate().map(|(i, eff)| {
        let marker = if i == state.sel_effect && state.focus == 0 { "▶ " } else { "  " };
        ListItem::new(Line::from(vec![Span::raw(marker), Span::styled(eff.name.clone(), Style::default())]))
    }).collect();

    let list = List::new(items).block(
        Block::default()
            .borders(Borders::ALL)
            .title(" Effects ")
            .title_bottom(Line::from(vec![Span::raw(" ↑↓ navigate  m output  f fps ").dim()]))
    );
    f.render_widget(list, area);
}

fn render_image_preview(f: &mut Frame, _area: ratatui::layout::Rect, state: &AppState) -> Result<(), String> {
    // For animated webp/gif wallpapers in test directory.
    let preview_path = PathBuf::from(WALLPAPER_DIR).join("anim.webp");
    
    if !preview_path.exists() {
        return Err(format!("Preview not found: {}", preview_path.display()));
    }

    // Load the image for ratatui rendering.
    use std::fs::File;
    let file = File::open(&preview_path)
        .map_err(|e| format!("Failed to open {}: {e}", preview_path.display()))?;
    
    let dyn_img = match preview_path.extension().and_then(|s| s.to_str()) {
        Some("png") | Some("jpg") | Some("jpeg") => image::ImageReader::open(&preview_path)?.decode(),
        _ => return Err("Unsupported format for static preview".into()),
    }.map_err(|e| e.to_string())?;

    // Use ratatui-image to render it.
    use ratatui_image::{resize, Resize};
    
    let picker = Picker::halfblocks(); // Placeholder protocol detection.
    
    let size = match _area.size() {
        (Some(w), Some(h)) => (w as u32, h as u32),
        _ => return Err("Invalid area size".into()),
    };

    let img_widget = RatatuiImage::new(&dyn_img); // Simplified - should use proper picker.
    
    // TODO: Proper integration with ratatui-image StatefulImage or Image widget.
    Ok(())
}

fn render_fallback_text(f: &mut Frame, area: ratatui::layout::Rect) {
    let msg = Line::from(Span::styled("(Image preview unavailable)", Style::default().dim()));
    f.render_widget(Paragraph::new(msg).block(Block::default().borders(Borders::ALL)), area);
}

fn render_footer(f: &mut Frame, area: ratatui::layout::Rect, state: &AppState) {
    let output_str = if state.outputs.is_empty() { "no outputs".to_string() } else {
        format!("{} {}x{}", 
            state.outputs[state.cur_output].name, 
            state.outputs[state.cur_output].res_x, 
            state.outputs[state.cur_output].res_y
        )
    };

    let line = Line::from(vec![
        Span::raw("Output "),
        Span::styled(output_str, Style::default().fg(Color::Green).bold()),
        Span::raw("   |   q quit  Tab focus  ↑↓ select"),
    ]);

    f.render_widget(Paragraph::new(line).block(Block::default().borders(Borders::ALL)), area);
}