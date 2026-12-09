//! blackwall daemon: owns one wallpaper worker thread per output and exposes
//! a tiny JSON-lines control protocol over a unix socket.
//!
//! Lifecycle is explicit (awww-style): the user starts `blackwall daemon`
//! (e.g. from Hyprland's exec-once); CLI clients (`img`, `effect`, `query`)
//! connect as thin RPC callers. The daemon persists every change to
//! `state.toml`, so restarts restore the desktop exactly as it was.

use std::collections::HashMap;
use std::time::Duration;
use std::io::{BufRead, BufReader, Write};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use crate::config::{self, Assignment, Config, StateMap};
use crate::engine::{EngineError, GpuContext};
use crate::sinks::wayland::{LiveCmd, RunConfig, StartContent};

type WorkerMap = HashMap<String, Sender<LiveCmd>>;

/// Daemon options (CLI flags).
#[derive(Default)]
pub struct DaemonOptions {
    /// Disable occlusion pausing for every worker.
    pub no_pause: bool,
}

/// Start the daemon in the foreground: enumerate outputs, spawn one worker
/// per output (restoring persisted assignments), then serve the socket until
/// killed (Ctrl-C / SIGTERM). Never returns under normal operation.
pub fn run(opts: DaemonOptions) -> Result<(), EngineError> {
    let cfg = Config::load();
    Config::ensure_written().map_err(|e| EngineError(format!("config write failed: {e}")))?;

    let ctx = Arc::new(GpuContext::new()?);
    let outputs = crate::sinks::wayland::list_outputs()?;
    if outputs.is_empty() {
        return Err(EngineError("no wl_output globals found".into()));
    }

    // Restore persisted assignments (fall back to the configured default).
    let mut state = StateMap::load();
    for (name, _, _) in &outputs {
        if !state.contains_key(name) {
            state.insert(
                name.clone(),
                Assignment::Effect { id: cfg.default_effect.clone(), params: None },
            );
        }
    }

    // ---- Spawn one worker thread per output. -------------------------------
    let mut workers: WorkerMap = HashMap::new();
    for (name, w, h) in &outputs {
        let assignment = state.get(name).cloned().unwrap_or_default();

        let (content, start_params, desc) = match &assignment {
            Assignment::Effect { id, params } => {
                if crate::effects::get(id).is_none() {
                    eprintln!(
                        "[blackwall] state for '{name}' references unknown effect '{id}' — using '{}'",
                        cfg.default_effect
                    );
                    (
                        StartContent::Effect(cfg.default_effect.clone()),
                        vec![],
                        format!("effect:{}", cfg.default_effect),
                    )
                } else {
                    (StartContent::Effect(id.clone()), params.clone().unwrap_or_default(), format!("effect:{id}"))
                }
            }
            Assignment::Image { path } => (
                StartContent::Image(path.display().to_string()),
                vec![],
                format!("image:{}", path.display()),
            ),
        };

        let (tx, rx) = std::sync::mpsc::channel::<LiveCmd>();
        workers.insert(name.clone(), tx);

        let ctx2 = Arc::clone(&ctx);
        let name2 = name.clone();
        std::thread::spawn(move || {
            let detector: Box<dyn crate::occlusion::OcclusionDetector> = if opts.no_pause {
                Box::new(crate::occlusion::NoopDetector)
            } else {
                crate::occlusion::detect(Default::default())
            };

            let mut uniforms = crate::engine::Uniforms::default();
            let rcfg = RunConfig {
                content,
                output: Some(name2.clone()),
                fps: cfg.fps,
                params: start_params,
            };

            match crate::sinks::wayland::run(&ctx2, &rcfg, &mut uniforms, detector, rx) {
                Ok(()) => eprintln!("[blackwall] worker '{name2}' exited cleanly"),
                Err(e) => eprintln!("[blackwall] worker '{name2}' failed: {e}"),
            }
        });
        eprintln!("[blackwall] worker '{name}' started ({w}x{h}, {desc})");
    }

    if workers.is_empty() {
        return Err(EngineError("no wallpaper workers could be started".into()));
    }

    let workers = Arc::new(workers);
    let state = Arc::new(Mutex::new(state));

    // Persist the initial snapshot right away (default_effect entries etc).
    save_state(&state)?;

    // ---- Serve the control socket. -----------------------------------------
    let sock = config::socket_path();
    if sock.exists() {
        let _ = std::fs::remove_file(&sock);
    }
    let listener = std::os::unix::net::UnixListener::bind(&sock)
        .map_err(|e| EngineError(format!("socket bind failed ({}): {e}", sock.display())))?;
    eprintln!("[blackwall] daemon listening on {}", sock.display());

    for conn in listener.incoming() {
        let Ok(stream) = conn else { continue };
        let workers = Arc::clone(&workers);
        let state = Arc::clone(&state);
        std::thread::spawn(move || {
            if let Err(e) = serve_conn(stream, &workers, &state) {
                eprintln!("[blackwall] client error: {e}");
            }
        });
    }
    Ok(())
}

fn save_state(state: &Arc<Mutex<StateMap>>) -> Result<(), EngineError> {
    let guard = state.lock().unwrap_or_else(|p| p.into_inner());
    guard.save().map_err(|e| EngineError(format!("state save failed: {e}")))
}

/// Handle one client connection: read JSON lines until EOF, reply per line.
fn serve_conn(
    mut stream: std::os::unix::net::UnixStream,
    workers: &Arc<WorkerMap>,
    state: &Arc<Mutex<StateMap>>,
) -> Result<(), EngineError> {
    let mut reader = BufReader::new(stream.try_clone()?);
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Ok(()); // client hung up
        }
        let req: Value = match serde_json::from_str(line.trim()) {
            Ok(v) => v,
            Err(e) => {
                let _ = writeln!(stream, "{}", json!({"ok": false, "error": format!("bad request: {e}")}));
                continue;
            }
        };
        let resp = dispatch(&req, workers, state);
        let is_stop = req.get("cmd").and_then(Value::as_str) == Some("stop");
        if writeln!(stream, "{resp}").is_err() {
            return Ok(());
        }
        let _ = stream.flush();
        if is_stop {
            // Give the client a moment to read the reply, then leave: workers
            // got LiveCmd::Stop and their surfaces are already being destroyed.
            std::thread::sleep(Duration::from_millis(150));
            std::process::exit(0);
        }
    }
}

fn dispatch(req: &Value, workers: &Arc<WorkerMap>, state: &Arc<Mutex<StateMap>>) -> Value {
    match req.get("cmd").and_then(Value::as_str) {
        Some("query") => {
            let guard = state.lock().unwrap_or_else(|p| p.into_inner());
            let mut assignments = serde_json::Map::new();
            for (name, a) in guard.iter() {
                assignments.insert(name.clone(), assignment_to_json(a));
            }
            json!({"ok": true, "workers": workers.keys().collect::<Vec<_>>(), "assignments": assignments})
        }
        Some("set") => {
            let target = req.get("target").and_then(Value::as_str).unwrap_or("all");
            let Some(assign) = json_to_assignment(req.get("assignment")) else {
                return json!({"ok": false, "error": "missing/invalid 'assignment'"});
            };

            // Validate effect ids up front so clients get a synchronous error.
            if let Assignment::Effect { id, .. } = &assign {
                if crate::effects::get(id).is_none() {
                    return json!({"ok": false, "error": format!("unknown effect '{id}'")});
                }
            }

            let targets: Vec<String> = match target {
                "all" => workers.keys().cloned().collect(),
                name => {
                    if workers.contains_key(name) {
                        vec![name.to_string()]
                    } else {
                        return json!({"ok": false, "error": format!("unknown output '{target}'")});
                    }
                }
            };

            let mut applied = Vec::new();
            for name in &targets {
                // Push the assignment into the worker via LiveCmd.
                match &assign {
                    Assignment::Effect { id, params } => {
                        if let Some(tx) = workers.get(name) {
                            let _ = tx.send(LiveCmd::Switch(id.clone()));
                            if let Some(p) = params {
                                let _ = tx.send(LiveCmd::SetParams(p.clone()));
                            }
                            applied.push(name.clone());
                        }
                    }
                    Assignment::Image { path } => {
                        if let Some(tx) = workers.get(name) {
                            let _ = tx.send(LiveCmd::SetImage(path.display().to_string()));
                            applied.push(name.clone());
                        }
                    }
                }
            }

            if applied.is_empty() {
                return json!({"ok": false, "error": "no workers matched"});
            }

            // Optional per-command fps cap for the targeted workers.
            if let Some(f) = req.get("fps").and_then(Value::as_u64) {
                for name in &applied {
                    if let Some(tx) = workers.get(name) {
                        let _ = tx.send(LiveCmd::SetFps(f as u32));
                    }
                }
            }

            // Persist + report.
            let mut guard = state.lock().unwrap_or_else(|p| p.into_inner());
            for name in &applied {
                guard.insert(name.clone(), assign.clone());
            }
            drop(guard);
            if let Err(e) = save_state(state) {
                return json!({"ok": false, "error": e.to_string()});
            }
            json!({"ok": true, "applied": applied})
        }
        Some("stop") => {
            for tx in workers.values() {
                let _ = tx.send(LiveCmd::Stop);
            }
            // Remove the socket so a stale path never confuses clients.
            let _ = std::fs::remove_file(config::socket_path());
            json!({"ok": true, "applied": ["all"]})
        }
        Some(other) => json!({"ok": false, "error": format!("unknown cmd '{other}'")}),
        None => json!({"ok": false, "error": "missing 'cmd'"}),
    }
}

fn assignment_to_json(a: &Assignment) -> Value {
    match a {
        Assignment::Effect { id, params } => json!({"kind": "effect", "id": id, "params": params}),
        Assignment::Image { path } => json!({"kind": "image", "path": path.display().to_string()}),
    }
}

fn json_to_assignment(v: Option<&Value>) -> Option<Assignment> {
    let v = v?;
    match v.get("kind").and_then(Value::as_str)? {
        "effect" => {
            let id = v.get("id")?.as_str()?.to_string();
            let params = v.get("params").and_then(Value::as_array).map(|arr| {
                arr.iter().filter_map(Value::as_f64).map(|f| f as f32).collect()
            });
            Some(Assignment::Effect { id, params })
        }
        "image" => Some(Assignment::Image { path: config::expand_tilde(v.get("path")?.as_str()?) }),
        _ => None,
    }
}

// ------------------------------ client side ---------------------------------

/// Send one JSON-lines request to the daemon and await the single response.
pub fn request(req: &Value) -> Result<Value, String> {
    use std::os::unix::net::UnixStream;
    use std::time::Duration;

    let mut stream = UnixStream::connect(config::socket_path())
        .map_err(|_| "daemon not running — start it with `blackwall daemon`".to_string())?;
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| e.to_string())?;

    let mut line = serde_json::to_string(req).map_err(|e| e.to_string())?;
    line.push('\n');
    stream.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
    stream.flush().map_err(|e| e.to_string())?;

    let mut reader = BufReader::new(stream);
    let mut resp = String::new();
    reader.read_line(&mut resp).map_err(|e| e.to_string())?;
    serde_json::from_str(resp.trim()).map_err(|e| format!("bad daemon response: {e}"))
}
