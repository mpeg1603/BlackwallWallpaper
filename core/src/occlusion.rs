//! Occlusion-aware power saving: pause rendering when an opaque fullscreen
//! window covers the wallpaper (a game), keep it running for transparent
//! fullscreen windows (e.g. a terminal).
//!
//! Hyprland implementation: subscribe to the compositor IPC event socket and,
//! whenever window state changes, query `hyprctl clients -j` once and evaluate
//! the rule set below. Other compositors get the no-op detector.

use std::io::{BufRead, BufReader};
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::thread::JoinHandle;
use std::time::Duration;

/// Which windows count as "covering" (blocking) the wallpaper.
#[derive(Clone, Debug)]
pub struct OcclusionPolicy {
    /// Window classes that keep rendering even in fullscreen (known-transparent
    /// apps). Compared case-insensitively against `class`/`initialClass`.
    pub keep_for: Vec<String>,
}

impl Default for OcclusionPolicy {
    fn default() -> Self {
        // Terminals commonly run with transparency; games never are.
        Self {
            keep_for: vec![
                "kitty".into(),
                "Alacritty".into(),
                "foot".into(),
                "konsole".into(),
                "gnome-terminal-server".into(),
                "org.wezfurlong.wezterm".into(),
                "ghostty".into(),
            ],
        }
    }
}

/// Result of one evaluation: should the render loop be paused?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderState {
    Running,
    Paused,
}

/// Trait so other compositors can plug in their own detectors.
pub trait OcclusionDetector: Send {
    /// Latest known state (non-blocking; cheap to call every frame).
    fn state(&mut self) -> RenderState;
    /// Optional description for logs/TUI.
    fn describe(&self) -> String;
}

/// No-op detector: always render. Used on non-Hyprland compositors.
pub struct NoopDetector;
impl OcclusionDetector for NoopDetector {
    fn state(&mut self) -> RenderState {
        RenderState::Running
    }
    fn describe(&self) -> String {
        "occlusion: unsupported compositor (always rendering)".into()
    }
}

/// Hyprland detector. A background thread watches the IPC socket and refreshes
/// an AtomicI32 state; `state()` is a single atomic load — safe in the hot loop.
pub struct HyprlandDetector {
    rx: Receiver<RenderState>,
    _thread: Option<JoinHandle<()>>,
}

impl HyprlandDetector {
    /// Try to create the detector. Returns None if this isn't Hyprland or the
    /// IPC socket can't be reached.
    pub fn new(policy: OcclusionPolicy) -> Option<Self> {
        let sig = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
        let runtime = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/run/user/100".into());
        let socket_path = format!("{runtime}/hypr/{sig}/.socket2.sock");

        let (tx, rx) = mpsc::channel::<RenderState>();

        // The watcher thread owns the socket + hyprctl calls; it never touches GPU.
        let handle = std::thread::spawn(move || {
            watch_hyprland(&socket_path, policy, tx);
        });

        Some(Self {
            rx,
            _thread: Some(handle),
        })
    }
}

impl OcclusionDetector for HyprlandDetector {
    fn state(&mut self) -> RenderState {
        // Drain all pending updates; the last one wins. Never blocks.
        let mut s = RenderState::Running;
        while let Ok(next) = self.rx.try_recv() {
            s = next;
        }
        s
    }

    fn describe(&self) -> String {
        "occlusion: hyprland IPC".into()
    }
}

/// Which Hyprland events can change whether a fullscreen window covers us.
fn is_relevant_event(line: &str) -> bool {
    let name = line.split(">>").next().unwrap_or("");
    matches!(
        name,
        "openwindow"
            | "closewindow"
            | "movewindow"
            | "movewindowv2"
            | "fullscreenstate"
            | "workspace"
            | "activespecial"
            | "createfile" // ignore; kept out on purpose below
    ) && name != "createfile"
}

fn watch_hyprland(socket_path: &str, policy: OcclusionPolicy, tx: mpsc::Sender<RenderState>) {
    use std::os::unix::net::UnixStream;

    // Initial evaluation before any events.
    let mut last = evaluate(&policy);
    let _ = tx.send(last);

    loop {
        let Ok(stream) = UnixStream::connect(socket_path) else {
            // Compositor gone or restarted; back off and retry.
            std::thread::sleep(Duration::from_secs(2));
            continue;
        };
        stream.set_read_timeout(Some(Duration::from_millis(500))).ok();

        let reader = BufReader::new(stream);
        for line in reader.lines() {
            match line {
                Ok(l) if is_relevant_event(&l) => {
                    // Small debounce: batch bursts of events into one evaluation.
                    std::thread::sleep(Duration::from_millis(120));
                    let next = evaluate(&policy);
                    if next != last {
                        last = next;
                        if tx.send(next).is_err() {
                            return; // render loop died
                        }
                    }
                }
                Ok(_) => {}
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    // Read timeout: connection still alive, keep waiting.
                    continue;
                }
                Err(_) => break, // socket closed — reconnect loop below
            }
        }
    }
}

/// One-shot evaluation via `hyprctl clients -j`:
/// covered := some mapped, non-floating fullscreen client on ANY monitor that
/// is not in the keep-for allowlist.
fn evaluate(policy: &OcclusionPolicy) -> RenderState {
    let Ok(out) = Command::new("hyprctl").args(["clients", "-j"]).output() else {
        // hyprctl unavailable (PATH issues etc.): fail open — keep rendering.
        return RenderState::Running;
    };
    if !out.status.success() {
        return RenderState::Running;
    }

    #[derive(serde::Deserialize)]
    struct Client {
        mapped: bool,
        hidden: bool,
        floating: bool,
        fullscreen: u32,
        class: String,
        #[serde(default)]
        initial_class: Option<String>,
        #[serde(rename = "xwayland", default)]
        _xwayland: bool,
    }

    let clients: Vec<Client> = serde_json::from_slice(&out.stdout).unwrap_or_default();

    for c in &clients {
        if !c.mapped || c.hidden || c.floating || c.fullscreen == 0 {
            continue;
        }
        let allowed = policy
            .keep_for
            .iter()
            .any(|k| k.eq_ignore_ascii_case(&c.class) || c.initial_class.as_deref().is_some_and(|ic| ic.eq_ignore_ascii_case(k)));
        if !allowed {
            return RenderState::Paused;
        }
    }
    RenderState::Running
}

/// Build the best detector available on this system.
pub fn detect(policy: OcclusionPolicy) -> Box<dyn OcclusionDetector> {
    match HyprlandDetector::new(policy) {
        Some(d) => Box::new(d),
        None => Box::new(NoopDetector),
    }
}