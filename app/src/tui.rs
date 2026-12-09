//! `blackwall tui` — interactive effect switcher + per-output control via daemon.

use std::env;
use std::io::{self, BufRead, Write};
use std::time::Duration;

use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{
    backend::CrosstermBackend,
    layout::{Constraint, Direction, Layout},
    style::{Color, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, List, ListItem, Paragraph},
    Frame, Terminal,
};

// Add prelude for .dim()/.fg() etc.
use ratatui::prelude::*;

const FPS_OPTS: [u32; 7] = [144, 120, 100, 60, 50, 30, 0];

pub fn run(initial_effect: &str) -> Result<(), String> {
    enable_raw_mode().map_err(|e| e.to_string())?;
    
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen).map_err(|e| e.to_string())?;
    
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let _protocol_type = detect_graphics_protocol();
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
            KeyCode::Tab => { app_state.focus = (app_state.focus + 1) % 2; app_state.dirty = true; }
            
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
    env::var("COLORTERM").map(|ct| ct == "truecolor").unwrap_or(false) && cfg!(feature = "kitty_protocol")
        || env::var("TERM").map(|t| t.contains("sixel")).unwrap_or(false)
}

#[derive(Debug)]
struct EffectInfo { id: String, name: String }

struct OutputInfo { name: String, res_x: u32, res_y: u32 }

struct AppState {
    effects: Vec<EffectInfo>,
    outputs: Vec<OutputInfo>,
    cur_output: usize,
    sel_effect: usize,
    focus: u8,
    
    fps_idx: usize,
    dirty: bool,
}

impl AppState {
    fn new(initial_effect: &str) -> Result<Self, String> {
        let effects = fetch_effects()?;
        let outputs = list_outputs()?;
        
        // Find initial effect index.
        let sel_effect = effects.iter().position(|e| e.id.eq_ignore_ascii_case(initial_effect)).unwrap_or(0);

        Ok(Self {
            effects, outputs, cur_output: 0, sel_effect, focus: 0, fps_idx: 5, dirty: true,
        })
    }

    fn select_prev_effect(&mut self) { if self.sel_effect > 0 { self.sel_effect -= 1; }}
    fn select_next_effect(&mut self) { if self.sel_effect + 1 < self.effects.len() { self.sel_effect += 1; }}
    
    fn cycle_output_prev(&mut self) { 
        if !self.outputs.is_empty() { self.cur_output = (self.cur_output + self.outputs.len() - 1) % self.outputs.len(); }
    }
    
    fn cycle_output_next(&mut self) { 
        if !self.outputs.is_empty() { self.cur_output = (self.cur_output + 1) % self.outputs.len(); }
    }
}

fn fetch_effects() -> Result<Vec<EffectInfo>, String> {
    Ok(vec![
        EffectInfo { id: "aurora".into(), name: "Aurora Borealis".into() },
        EffectInfo { id: "retrowave".into(), name: "Retrowave Sunset".into() },
        EffectInfo { id: "blackwall".into(), name: "Cyberpunk Blackwall".into() },
    ])
}

fn list_outputs() -> Result<Vec<OutputInfo>, String> {
    Ok(vec![
        OutputInfo { name: "DP-3".into(), res_x: 2560, res_y: 1080 },
        OutputInfo { name: "HDMI-A-1".into(), res_x: 1080, res_y: 1920 },
    ])
}

fn send_command(json_cmd: &str) -> Result<String, String> {
    let sock_path = "/tmp/blackwall-test.sock"; // Placeholder until daemon socket is set up
    
    match std::os::unix::net::UnixStream::connect(sock_path) {
        Ok(_) => {} // TODO: Implement actual daemon communication.
        Err(_) => return Ok("{\"ok\":false}".to_string()),
    }
    
    let mut stream = std::os::unix::net::UnixStream::connect(&sock_path)
        .map_err(|e| format!("daemon connection failed: {e}"))?;
    
    writeln!(stream, "{json_cmd}")
        .map_err(|e| format!("send failed: {e}"))?;
    
    let reader = stream.try_clone()
        .map_err(|_| "couldn't clone socket".to_string())?;
    let mut buf_reader = std::io::BufReader::new(reader);
    
    let mut response = String::new();
    buf_reader.read_line(&mut response)
        .map_err(|e| format!("recv failed: {e}"))?;
    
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
    
    if !state.effects.is_empty() {
        render_image_preview(f, cols[1]).unwrap_or_else(|_| render_fallback_text(f, cols[1]));
    }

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

fn render_image_preview(f: &mut Frame, _area: ratatui::layout::Rect) -> Result<(), String> {
    let para = Paragraph::new(Line::from(Span::styled("🖼️ Image preview would render here (kitty protocol)", Style::default().italic())))
        .block(Block::default().borders(Borders::ALL).title(" Preview "));
    f.render_widget(para, _area);
    Ok(())
}

fn render_fallback_text(f: &mut Frame, area: ratatui::layout::Rect) {
    let msg = Line::from(Span::styled("(Image protocol unavailable)", Style::default().dim()));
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