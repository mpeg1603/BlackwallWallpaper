//! `blackwall tui` — interactive effect switcher with a live preview.
//!
//! The wallpaper keeps rendering on its layer-shell surface behind the
//! terminal; this UI only sends control commands (effect / params / output /
//! fps) over an mpsc channel into the render loop. With a transparent
//! terminal you see the preview around the panel immediately.

use std::io;
use std::sync::mpsc::channel;
use std::time::Duration;

use blackwall_core::effects::{self, Effect};
use blackwall_core::sinks::wayland::{self, LiveCmd, RunConfig};

use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{
    backend::CrosstermBackend,
    layout::{Constraint, Direction, Layout},
    style::{Color, Modifier, Style, Stylize},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, List, ListItem, Paragraph},
    Frame, Terminal,
};

/// FPS cap choices (0 = compositor vsync only). Caps above the monitor's
/// refresh simply pace below vsync — harmless.
const FPS_OPTS: [u32; 7] = [144, 120, 100, 60, 50, 30, 0];
/// Param slider granularity: 48 steps across each param's min..max range.
const STEPS: f32 = 48.0;

pub fn run(initial_effect: &str) -> Result<String, String> {
    let all = effects::all();
    let mut sel_effect = all
        .iter()
        .position(|e| e.id.eq_ignore_ascii_case(initial_effect))
        .unwrap_or(0);

    // Param values for the current effect (mirrors what the worker seeds).
    let mut params = param_defaults(&all[sel_effect]);
    let mut sel_param = 0usize;

    // Outputs: enumerated over a throwaway connection.
    let outputs = wayland::list_outputs().map_err(|e| e.to_string())?;
    let mut sel_output: Option<usize> = None; // None = compositor's choice
    let mut sel_fps = 5; // default to the 30 entry

    let mut focus_params = false;
    let mut dirty = true; // redraw / resend flag

    // ---- Spawn the live wallpaper worker. ----
    let (tx, rx) = channel::<LiveCmd>();
    let initial_id = all[sel_effect].id.to_string();
    let handle = std::thread::spawn(move || -> Result<(), String> {
        let ctx = blackwall_core::engine::GpuContext::new().map_err(|e| e.to_string())?;
        let detector: Box<dyn blackwall_core::occlusion::OcclusionDetector> =
            blackwall_core::occlusion::detect(Default::default());
        let cfg = RunConfig {
            content: blackwall_core::sinks::wayland::StartContent::Effect(initial_id),
            output: None,
            fps: FPS_OPTS[5],
            params: vec![],
        }; // 30
        let mut uniforms = blackwall_core::engine::Uniforms::default();
        wayland::run(&ctx, &cfg, &mut uniforms, detector, rx).map_err(|e| e.to_string())
    });

    // ---- Terminal setup. ----
    enable_raw_mode().map_err(|e| e.to_string())?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen).map_err(|e| e.to_string())?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend).map_err(|e| e.to_string())?;

    // NOTE: no SetOutput here — sel_output starts as None ("auto"), letting the
    // compositor place the surface (focused monitor). 'm' cycles explicitly.

    let result: Result<String, String> = loop {
        if dirty {
            terminal.draw(|f| ui(f, all, sel_effect, focus_params, sel_param, &params, &outputs, sel_output, FPS_OPTS[sel_fps])).map_err(|e| e.to_string())?;
            dirty = false;
        }

        // Poll keyboard with a timeout so the UI stays responsive.
        if !event::poll(Duration::from_millis(80)).map_err(|e| e.to_string())? {
            continue;
        }
        let Event::Key(key) = event::read().map_err(|e| e.to_string())? else { continue };
        if key.kind != KeyEventKind::Press {
            continue;
        }

        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => break Ok(format!("quit (effect '{}' stopped)", all[sel_effect].id)),
            KeyCode::Char('c') if key.modifiers.contains(event::KeyModifiers::CONTROL) => {
                break Ok("quit".into())
            }
            // Focus toggle between the effect list and the params panel.
            KeyCode::Tab => { focus_params = !focus_params; dirty = true; }

            KeyCode::Up | KeyCode::Char('k') => {
                if focus_params && !all[sel_effect].params.is_empty() {
                    sel_param = sel_param.saturating_sub(1);
                } else if !focus_params && sel_effect > 0 {
                    sel_effect -= 1;
                    params = param_defaults(&all[sel_effect]);
                    sel_param = 0;
                    let _ = tx.send(LiveCmd::Switch(all[sel_effect].id.to_string()));
                }
                dirty = true;
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if focus_params && !all[sel_effect].params.is_empty() {
                    sel_param = (sel_param + 1).min(all[sel_effect].params.len() - 1);
                } else if !focus_params && sel_effect + 1 < all.len() {
                    sel_effect += 1;
                    params = param_defaults(&all[sel_effect]);
                    sel_param = 0;
                    let _ = tx.send(LiveCmd::Switch(all[sel_effect].id.to_string()));
                }
                dirty = true;
            }

            KeyCode::Left | KeyCode::Char('h') => { adjust(&mut params, &all[sel_effect], sel_param, -1.0); resend(&tx, &params); dirty = true; }
            KeyCode::Right | KeyCode::Char('l') => { adjust(&mut params, &all[sel_effect], sel_param, 1.0); resend(&tx, &params); dirty = true; }

            // Monitor cycle (wraps back to "auto").
            KeyCode::Char('m') if !outputs.is_empty() => {
                sel_output = match sel_output {
                    None => Some(0),
                    Some(i) if i + 1 < outputs.len() => Some(i + 1),
                    _ => None,
                };
                if let Some(i) = sel_output {
                    let _ = tx.send(LiveCmd::SetOutput(outputs[i].0.clone()));
                }
                dirty = true;
            }

            // FPS cap cycle.
            KeyCode::Char('f') => {
                sel_fps = (sel_fps + 1) % FPS_OPTS.len();
                let _ = tx.send(LiveCmd::SetFps(FPS_OPTS[sel_fps]));
                dirty = true;
            }

            _ => {}
        }
    };

    // ---- Teardown: stop the worker, restore the terminal. ----
    let _ = tx.send(LiveCmd::Stop);
    drop(tx);
    let worker_result = handle.join();
    disable_raw_mode().map_err(|e| e.to_string())?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen).map_err(|e| e.to_string())?;

    match (&result, worker_result) {
        (Err(e), _) => Err(format!("{e} (worker may have failed — see messages above)")),
        (Ok(msg), Ok(Ok(()))) => Ok(msg.to_string()),
        (Ok(_), Ok(Err(e))) => Err(e),
        (Ok(_), Err(_)) => Err("wallpaper worker panicked".into()),
    }
}

/// Current effect's default param values (as the engine seeds them).
fn param_defaults(effect: &Effect) -> Vec<f32> {
    let mut u = blackwall_core::engine::Uniforms::default();
    effects::seed_params(effect, &mut u);
    u.params.to_vec()
}

/// Move one slider by `dir` steps and clamp to its declared range.
fn adjust(params: &mut [f32], effect: &Effect, idx: usize, dir: f32) {
    let Some(p) = effect.params.get(idx) else { return };
    let span = p.max - p.min;
    params[idx] = (params[idx] + dir * span / STEPS).clamp(p.min, p.max);
}

fn resend(tx: &std::sync::mpsc::Sender<LiveCmd>, params: &[f32]) {
    let _ = tx.send(LiveCmd::SetParams(params.to_vec()));
}

// ---------------------------------------------------------------- UI -------

fn ui(
    f: &mut Frame,
    all: &'static [Effect],
    sel_effect: usize,
    focus_params: bool,
    sel_param: usize,
    params: &[f32],
    outputs: &[(String, u32, u32)],
    sel_output: Option<usize>,
    fps: u32,
) {
    // Clear the whole frame so stale stderr spills don't shine through.
    f.render_widget(Clear, f.area());

    let outer = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(6), Constraint::Length(3)])
        .split(f.area());

    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(34), Constraint::Percentage(66)])
        .split(outer[0]);

    render_effects(f, cols[0], all, sel_effect, focus_params);
    render_details(f, cols[1], all, sel_effect, focus_params, sel_param, params);
    render_footer(f, outer[1], outputs, sel_output, fps);
}

fn render_effects(f: &mut Frame, area: ratatui::layout::Rect, all: &'static [Effect], sel: usize, focus_params: bool) {
    let border = if !focus_params { Style::new().fg(Color::Cyan).add_modifier(Modifier::BOLD) } else { Style::new().fg(Color::DarkGray) };

    let items: Vec<ListItem> = all
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let marker = if i == sel { "▶ " } else { "  " };
            let style = if i == sel {
                Style::new().fg(Color::White).add_modifier(Modifier::BOLD)
            } else {
                Style::new()
            };
            ListItem::new(Line::from(vec![
                Span::styled(marker, border),
                Span::styled(e.name.to_string(), style),
            ]))
        })
        .collect();

    let list = List::new(items).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(border)
            .title(" Effects ")
            .title_bottom(Line::from(" ↑↓ move  Tab settings ").fg(Color::DarkGray)),
    );
    f.render_widget(list, area);
}

fn render_details(
    f: &mut Frame,
    area: ratatui::layout::Rect,
    all: &'static [Effect],
    sel_effect: usize,
    focus_params: bool,
    sel_param: usize,
    params: &[f32],
) {
    let e = &all[sel_effect];
    let border = if focus_params { Style::new().fg(Color::Cyan).add_modifier(Modifier::BOLD) } else { Style::new().fg(Color::DarkGray) };

    let mut lines: Vec<Line> = vec![
        Line::from(Span::styled(e.description.to_string(), Style::new().italic())),
        Line::from(""),
    ];

    if e.params.is_empty() {
        lines.push(Line::from(Span::styled("no tunable settings", Style::new().dim())));
    } else {
        for (i, p) in e.params.iter().enumerate() {
            let v = params.get(i).copied().unwrap_or(p.def);
            let ratio = ((v - p.min) / (p.max - p.min)).clamp(0.0, 1.0);
            let filled = (ratio * 24.0).round() as usize;

            let selected = focus_params && i == sel_param;
            let base = if selected {
                Style::new().fg(Color::White).add_modifier(Modifier::BOLD)
            } else {
                Style::new()
            };
            let cursor = if selected { "❱ " } else { "  " };

            lines.push(Line::from(vec![
                Span::styled(cursor, base.fg(if selected { Color::Cyan } else { Color::DarkGray })),
                Span::styled(format!("{:<16}", p.name), base),
                Span::styled("▰".repeat(filled), Style::new().fg(Color::Magenta)),
                Span::styled("▱".repeat(24 - filled), Style::new().fg(Color::DarkGray)),
                Span::styled(format!(" {v:.2}"), base.fg(Color::Yellow)),
            ]));
        }
    }

    let para = Paragraph::new(lines).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(border)
            .title(format!(" {} settings ", e.name))
            .title_bottom(Line::from(" ←→ adjust  m monitor  f fps  q quit ").fg(Color::DarkGray)),
    );
    f.render_widget(para, area);
}

fn render_footer(f: &mut Frame, area: ratatui::layout::Rect, outputs: &[(String, u32, u32)], sel_output: Option<usize>, fps: u32) {
    let monitor = match sel_output {
        Some(i) => format!("{} {}x{}", outputs[i].0, outputs[i].1, outputs[i].2),
        None => "auto (compositor picks)".to_string(),
    };
    let fps_s = if fps == 0 { "vsync".to_string() } else { format!("{fps} fps") };

    let line = Line::from(vec![
        Span::styled(" monitor ", Style::new().fg(Color::DarkGray)),
        Span::styled(monitor, Style::new().fg(Color::Green).add_modifier(Modifier::BOLD)),
        Span::styled("   cap ", Style::new().fg(Color::DarkGray)),
        Span::styled(fps_s, Style::new().fg(Color::Green).add_modifier(Modifier::BOLD)),
        Span::styled("   blackwall tui — live preview behind this panel", Style::new().dim()),
    ]);
    let para = Paragraph::new(line).block(Block::default().borders(Borders::ALL));
    f.render_widget(para, area);
}