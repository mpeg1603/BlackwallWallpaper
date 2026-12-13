//! blackwall daemon: owns one wallpaper worker thread per output and exposes
//! a tiny JSON-lines control protocol over a unix socket.
//!
//! Lifecycle is explicit (awww-style): the user starts `blackwall daemon`
//! (e.g. from Hyprland's exec-once); CLI clients (`img`, `effect`, `query`)
//! connect as thin RPC callers. The daemon persists every change to
//! `state.toml`, so restarts restore the desktop exactly as it was.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use std::io::{BufRead, BufReader, Write};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use crate::config::{self, Assignment, Config, StateMap};
use crate::engine::{EngineError, GpuContext};
use crate::sinks::wayland::{ImageFit, LiveCmd, RunConfig, SetImageData, StartContent};

type WorkerMap = HashMap<String, Sender<LiveCmd>>;

/// Per-output slideshow generations: every content change bumps the output's
/// counter; rotation threads compare against their own and exit when stale.
type SlideGens = Arc<Mutex<HashMap<String, u64>>>;

// ------------------------------ slideshow core -------------------------------

const IMAGE_EXTS: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];

/// Deterministic 64-bit FNV-1a over a string — stable shuffle key across runs.
fn fnv_hash(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Wallpaper images directly inside `dir`, in a stable pseudo-shuffled order
/// (sorted by FNV hash of the file name — new files slot in deterministically).
pub fn scan_images(dir: &std::path::Path) -> Vec<PathBuf> {
    let mut out: Vec<(u64, PathBuf)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let ok = p
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| IMAGE_EXTS.contains(&e.to_ascii_lowercase().as_str()))
                .unwrap_or(false);
            if ok {
                let key = fnv_hash(&p.file_name().map(|f| f.to_string_lossy()).unwrap_or_default());
                out.push((key, p));
            }
        }
    }
    out.sort();
    out.into_iter().map(|(_, p)| p).collect()
}

/// Bump (and return) the slideshow generation for `name`. Called on every
/// assignment change so any running rotation thread for that output retires.
fn bump_slide_gen(gens: &SlideGens, clock: &AtomicU64, name: &str) -> u64 {
    let g = clock.fetch_add(1, Ordering::Relaxed) + 1;
    gens.lock().unwrap_or_else(|p| p.into_inner()).insert(name.to_string(), g);
    g
}

/// Rotation thread: every `interval_secs`, advance through the folder's hash-
/// shuffled image list and push the next file to this output's worker. Re-scans
/// each tick so added/removed files are picked up live; exits as soon as a
/// newer assignment replaces it (generation mismatch) or the sender drops.
fn spawn_slideshow(
    tx: Sender<LiveCmd>,
    gens: SlideGens,
    name: String,
    dir: PathBuf,
    interval_secs: u64,
    slide_gen: u64,
    mut idx: usize,
) {
    std::thread::spawn(move || {
        let interval = Duration::from_secs(interval_secs.max(5));
        loop {
            // Sleep in short slices so a replaced slideshow dies within ~250ms.
            let step = Duration::from_millis(250);
            let mut waited = Duration::ZERO;
            while waited < interval {
                std::thread::sleep(step);
                waited += step;
                let cur = gens.lock().unwrap_or_else(|p| p.into_inner()).get(&name).copied();
                if cur != Some(slide_gen) {
                    return; // superseded by a newer assignment
                }
            }

            let files = scan_images(&dir);
            if files.is_empty() {
                continue; // folder emptied: hold the current wallpaper
            }
            idx = (idx + 1) % files.len();
            let path = &files[idx];
            crate::logln!("[blackwall] slideshow '{name}' -> {}", path.display());
            if tx.send(LiveCmd::SetImage(SetImageData::plain(path.display().to_string()))).is_err() {
                return; // worker gone
            }
        }
    });
}

fn epoch_idx(len: usize) -> usize {
    let s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    (s as usize) % len.max(1)
}

/// Daemon options (CLI flags). Config-file values are layered underneath by
/// [`resolve_occlusion`] when a flag is absent.
#[derive(Default)]
pub struct DaemonOptions {
    /// Disable occlusion pausing for every worker (`--no-pause`).
    pub no_pause: bool,
    /// Window classes that keep rendering while covering an output
    /// (`--keep-for a,b,c`). `None` = flag absent: take the list from config.toml's
    /// `[occlusion] keep_for`, else the built-in terminal default. `Some(list)`
    /// replaces whatever lower layers say — including an EMPTY list, which means
    /// "no allowlist": any covering window pauses.
    pub keep_for: Option<Vec<String>>,
}

/// Occlusion settings after merging CLI flags over `[occlusion]` config values.
#[derive(Clone)]
pub struct ResolvedOcclusion {
    /// false => workers use a NoopDetector and always render (flag or config off).
    pub pause_enabled: bool,
    /// The allowlist policy every worker should detect with (only consulted when
    /// `pause_enabled`).
    pub policy: crate::occlusion::OcclusionPolicy,
}

impl ResolvedOcclusion {
    /// One-line description for the startup log / smoke tests.
    pub fn describe(&self) -> String {
        if !self.pause_enabled {
            return "occlusion: disabled — workers never pause".into();
        }
        let keep = if self.policy.keep_for.is_empty() {
            "no allowlist — ANY covering window pauses".to_string()
        } else {
            format!("keep-for [{}]", self.policy.keep_for.join(", "))
        };
        format!("occlusion: enabled, per-monitor; {keep}")
    }
}

/// Merge CLI flags and parsed config into the effective occlusion settings.
/// PURE (no I/O) so precedence is unit-testable; `run` calls this once before
/// spawning any worker.
///
/// Precedence — CLI flag > `[occlusion]` in config.toml > built-in default:
/// - Pausing is off when EITHER `--no-pause` was passed OR the config sets
///   `enabled = false`; otherwise on (default). A missing/absent flag never
///   re-enables what the config disabled — only a hypothetical future
///   `--pause`-style flag could, and none exists.
/// - The allowlist: an explicit CLI list wins; failing that an explicit config
///   `keep_for` wins (replacing wholesale); failing that the built-in terminal
///   default from [`crate::occlusion::OcclusionPolicy::default`]. An explicit
///   EMPTY list at either layer is a value, not absence: it means "no allowlist"
///   and shadows lower layers.
pub fn resolve_occlusion(no_pause_flag: bool, cli_keep_for: Option<Vec<String>>, oc: &crate::config::OcclusionConfig) -> ResolvedOcclusion {
    let mut policy = crate::occlusion::OcclusionPolicy::default();
    // CLI list first; else config list (if the key was present); else keep default.
    if let Some(list) = cli_keep_for.or_else(|| oc.keep_for.clone()) {
        policy.keep_for = list;
    }
    ResolvedOcclusion { pause_enabled: !no_pause_flag && oc.enabled, policy }
}

/// Start the daemon in the foreground: enumerate outputs, spawn one worker
/// per output (restoring persisted assignments), then serve the socket until
/// killed (Ctrl-C / SIGTERM). Never returns under normal operation.
pub fn run(opts: DaemonOptions) -> Result<(), EngineError> {
    let cfg = Config::load();
    Config::ensure_written().map_err(|e| EngineError(format!("config write failed: {e}")))?;

    // Occlusion settings, resolved once up front (CLI > config.toml > built-in
    // default — see resolve_occlusion) and cloned into every worker thread.
    let occlusion = resolve_occlusion(opts.no_pause, opts.keep_for.clone(), &cfg.occlusion);
    crate::logln!("[blackwall] {}", occlusion.describe());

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
    let slide_gens: SlideGens = Arc::new(Mutex::new(HashMap::new()));
    let slide_clock = Arc::new(AtomicU64::new(0));

    let mut workers: WorkerMap = HashMap::new();
    for (name, w, h) in &outputs {
        let assignment = state.get(name).cloned().unwrap_or_default();

        // Folder assignments boot on their first image; the rotation thread is
        // spawned once this output's worker sender exists.
        let mut folder_boot: Option<(PathBuf, u64, usize)> = None;

        let (content, start_params, desc) = match &assignment {
            Assignment::Effect { id, params } => {
                if crate::effects::get(id).is_none() {
                    crate::logln!(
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
            Assignment::Image { path, scaling, anchor } => (
                StartContent::Image(SetImageData {
                    path: path.display().to_string(),
                    fit: ImageFit { scaling: scaling.clone(), anchor: anchor.clone() },
                }),
                vec![],
                format!("image:{}{}", path.display(), match (scaling, anchor) {
                    (Some(sc), Some(an)) => format!("|{sc}:{an}"),
                    (Some(sc), None) => format!("|{sc}"),
                    _ => String::new(),
                }),
            ),
            Assignment::Folder { dir, interval_secs } => {
                let files = scan_images(dir);
                if files.is_empty() {
                    crate::logln!(
                        "[blackwall] folder '{}' has no images for '{name}' — using '{}'",
                        dir.display(),
                        cfg.default_effect
                    );
                    (
                        StartContent::Effect(cfg.default_effect.clone()),
                        vec![],
                        format!("effect:{}", cfg.default_effect),
                    )
                } else {
                    let start = epoch_idx(files.len());
                    folder_boot = Some((dir.clone(), *interval_secs, start));
                    (
                        StartContent::Image(SetImageData::plain(files[start].display().to_string())),
                        vec![],
                        format!("slideshow:{} ({} images)", dir.display(), files.len()),
                    )
                }
            }
        };

        let (tx, rx) = std::sync::mpsc::channel::<LiveCmd>();
        workers.insert(name.clone(), tx.clone());

        if let Some((dir, interval_secs, start)) = folder_boot {
            // Start the rotation from a fresh generation, continuing after the boot image.
            let slide_gen = bump_slide_gen(&slide_gens, &slide_clock, name);
            spawn_slideshow(tx, slide_gens.clone(), name.clone(), dir, interval_secs, slide_gen, start);
        }

        let ctx2 = Arc::clone(&ctx);
        let name2 = name.clone();
        let occlusion2 = occlusion.clone();
        std::thread::spawn(move || {
            // Detector choice per the pre-resolved settings (see resolve_occlusion):
            // pausing off → NoopDetector; on → best available detector with this policy.
            let detector: Box<dyn crate::occlusion::OcclusionDetector> = if !occlusion2.pause_enabled {
                Box::new(crate::occlusion::NoopDetector)
            } else {
                crate::occlusion::detect(occlusion2.policy.clone())
            };

            let mut uniforms = crate::engine::Uniforms::default();
            let rcfg = RunConfig {
                content,
                output: Some(name2.clone()),
                fps: cfg.fps,
                params: start_params,
            };

            match crate::sinks::wayland::run(&ctx2, &rcfg, &mut uniforms, detector, rx) {
                Ok(()) => crate::logln!("[blackwall] worker '{name2}' exited cleanly"),
                Err(e) => crate::logln!("[blackwall] worker '{name2}' failed: {e}"),
            }
        });
        crate::logln!("[blackwall] worker '{name}' started ({w}x{h}, {desc})");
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
    crate::logln!("[blackwall] daemon listening on {}", sock.display());

    for conn in listener.incoming() {
        let Ok(stream) = conn else { continue };
        let workers = Arc::clone(&workers);
        let state = Arc::clone(&state);
        let slide_gens2 = Arc::clone(&slide_gens);
        let slide_clock2 = Arc::clone(&slide_clock);
        std::thread::spawn(move || {
            if let Err(e) = serve_conn(stream, &workers, &state, &slide_gens2, &slide_clock2) {
                crate::logln!("[blackwall] client error: {e}");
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
    slide_gens: &SlideGens,
    slide_clock: &AtomicU64,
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
        let resp = dispatch(&req, workers, state, &slide_gens, &slide_clock);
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

fn dispatch(
    req: &Value,
    workers: &Arc<WorkerMap>,
    state: &Arc<Mutex<StateMap>>,
    slide_gens: &SlideGens,
    slide_clock: &AtomicU64,
) -> Value {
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
            // Folders must exist and hold at least one wallpaper image.
            let folder_files: Vec<PathBuf> = match &assign {
                Assignment::Folder { dir, .. } => {
                    if !dir.is_dir() {
                        return json!({"ok": false, "error": format!("not a directory: {}", dir.display())});
                    }
                    let files = scan_images(dir);
                    if files.is_empty() {
                        return json!({"ok": false, "error": format!("no wallpaper images in {}", dir.display())});
                    }
                    files
                }
                _ => Vec::new(),
            };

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
                // Any content change retires this output's slideshow ticker.
                bump_slide_gen(slide_gens, slide_clock, name);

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
                    Assignment::Image { path, scaling, anchor } => {
                        if let Some(tx) = workers.get(name) {
                            let _ = tx.send(LiveCmd::SetImage(SetImageData {
                                path: path.display().to_string(),
                                fit: ImageFit { scaling: scaling.clone(), anchor: anchor.clone() },
                            }));
                            applied.push(name.clone());
                        }
                    }
                    Assignment::Folder { dir, interval_secs } => {
                        if let Some(tx) = workers.get(name) {
                            // Show a starting image immediately (epoch-seeded for variety).
                            let start = epoch_idx(folder_files.len());
                            let _ = tx.send(LiveCmd::SetImage(SetImageData::plain(
                                folder_files[start].display().to_string(),
                            )));
                            // Rotation continues from there on its own thread.
                            let slide_gen = {
                                let g = slide_clock.fetch_add(1, Ordering::Relaxed) + 1;
                                slide_gens.lock().unwrap_or_else(|p| p.into_inner()).insert(name.clone(), g);
                                g
                            };
                            spawn_slideshow(tx.clone(), slide_gens.clone(), name.clone(), dir.clone(), *interval_secs, slide_gen, start);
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
        Assignment::Image { path, scaling, anchor } => json!({
            "kind": "image",
            "path": path.display().to_string(),
            "scaling": scaling,
            "anchor": anchor,
        }),
        Assignment::Folder { dir, interval_secs } => json!({
            "kind": "folder",
            "dir": dir.display().to_string(),
            "interval_secs": interval_secs,
        }),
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
        "image" => Some(Assignment::Image {
            path: config::expand_tilde(v.get("path")?.as_str()?),
            scaling: v.get("scaling").and_then(Value::as_str).map(str::to_string),
            anchor: v.get("anchor").and_then(Value::as_str).map(str::to_string),
        }),
        "folder" => Some(Assignment::Folder {
            dir: config::expand_tilde(v.get("dir")?.as_str()?),
            interval_secs: v.get("interval_secs").and_then(Value::as_u64)
                .unwrap_or(Assignment::DEFAULT_SLIDESHOW_SECS),
        }),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::OcclusionConfig;

    fn oc() -> OcclusionConfig {
        OcclusionConfig::default() // enabled = true, keep_for absent (built-in list)
    }

    /// Defaults everywhere: pausing on with the built-in terminal allowlist.
    #[test]
    fn no_flags_no_config_uses_built_in_default_policy() {
        let r = resolve_occlusion(false, None, &oc());
        assert!(r.pause_enabled);
        assert_eq!(r.policy.keep_for, crate::occlusion::OcclusionPolicy::default().keep_for);

        // Disabled config: pausing off, but the policy is still resolved (harmless).
        let off = OcclusionConfig { enabled: false, keep_for: None };
        assert!(!resolve_occlusion(false, None, &off).pause_enabled);

        // --no-pause flag beats an enabled config.
        assert!(!resolve_occlusion(true, None, &oc()).pause_enabled);
    }

    /// Config `[occlusion] keep_for` replaces the built-in list when present…
    #[test]
    fn config_keep_for_overrides_built_in_default() {
        let cfg = OcclusionConfig { enabled: true, keep_for: Some(vec!["mpv".into()]) };
        let r = resolve_occlusion(false, None, &cfg);
        assert!(r.pause_enabled);
        assert_eq!(r.policy.keep_for, vec!["mpv".to_string()]);

        // An explicit EMPTY config list stays empty: no allowlist at all.
        let cfg = OcclusionConfig { enabled: true, keep_for: Some(Vec::new()) };
        assert!(resolve_occlusion(false, None, &cfg).policy.keep_for.is_empty());
    }

    /// CLI flags win over the config file — both values, including an explicit
    /// empty `--keep-for` (no allowlist) shadowing a non-empty config list.
    #[test]
    fn cli_flags_override_config_file() {
        let cfg = OcclusionConfig { enabled: true, keep_for: Some(vec!["mpv".into(), "firefox".into()]) };

        // Non-empty CLI list replaces the config list wholesale.
        let r = resolve_occlusion(false, Some(vec!["kitty".into(), "foot".into()]), &cfg);
        assert_eq!(r.policy.keep_for, vec!["kitty".to_string(), "foot".to_string()]);

        // Explicit empty CLI list: still no allowlist (NOT the config's list).
        let r = resolve_occlusion(false, Some(Vec::new()), &cfg);
        assert!(r.policy.keep_for.is_empty(), "--keep-for '' must mean 'no allowlist', not fall back to config");

        // --no-pause disables regardless of enabled=true in config.
        assert!(!resolve_occlusion(true, None, &OcclusionConfig { enabled: true, keep_for: None }).pause_enabled);
    }

    /// describe() distinguishes the three user-visible states for logs/smoke tests.
    #[test]
    fn resolved_description_covers_all_states() {
        let d = resolve_occlusion(true, None, &oc());
        assert!(d.describe().starts_with("occlusion: disabled"));

        let d = resolve_occlusion(false, Some(Vec::new()), &oc());
        assert!(d.describe().contains("no allowlist"), "{}", d.describe());

        let d = resolve_occlusion(false, None, &oc());
        assert!(d.describe().contains("keep-for [kitty"), "{}", d.describe());
    }
}

