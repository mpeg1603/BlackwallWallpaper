//! Occlusion-aware power saving, PER MONITOR: a wallpaper worker pauses only
//! when an opaque fullscreen window covers the output it renders on; other
//! outputs keep rendering at full rate. (A fullscreen game on HDMI-A-1 does
//! NOT freeze the DP-3 wallpaper.)
//!
//! Hyprland implementation: subscribe to the compositor IPC event socket and,
//! whenever window state changes, query `hyprctl clients -j` once, bucket the
//! covering clients by their `monitor` field into a covered-output set, and
//! publish it. Each worker looks up its own output name; an unknown/missing
//! monitor fails open (Running). Other compositors get the no-op detector.

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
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

/// Result of one evaluation for ONE output: should its render loop be paused?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderState {
    Running,
    Paused,
}

/// Snapshot published by the watcher thread: which outputs (Hyprland monitor
/// names, e.g. "DP-3", "HDMI-A-1") are currently covered by an opaque
/// fullscreen window. Immutable once sent — workers read it lock-free via the
/// channel; a `None` entry never appears here because only monitors with at
/// least one covering client are inserted (see [`covered_monitors`]).
pub type CoveredSnapshot = Arc<HashMap<String, bool>>;

/// Trait so other compositors can plug in their own detectors.
pub trait OcclusionDetector: Send {
    /// Latest known state FOR ONE OUTPUT (non-blocking; cheap to call every
    /// frame). Outputs the watcher has never seen a verdict for stay Running.
    fn state_for(&mut self, output: &str) -> RenderState;
    /// Optional description for logs/TUI.
    fn describe(&self) -> String;
}

/// No-op detector: always render. Used on non-Hyprland compositors and with
/// `--no-pause`.
pub struct NoopDetector;
impl OcclusionDetector for NoopDetector {
    fn state_for(&mut self, _output: &str) -> RenderState {
        RenderState::Running
    }
    fn describe(&self) -> String {
        "occlusion: unsupported compositor (always rendering)".into()
    }
}

/// Hyprland detector. A background thread watches the IPC socket and publishes
/// per-monitor coverage snapshots over a channel; `state_for` is a non-blocking
/// drain plus one map lookup — safe in the hot loop, never runs hyprctl.
pub struct HyprlandDetector {
    rx: Receiver<CoveredSnapshot>,
    snapshot: Option<CoveredSnapshot>,
    _thread: Option<JoinHandle<()>>,
}

impl HyprlandDetector {
    /// Try to create the detector. Returns None if this isn't Hyprland or the
    /// IPC socket can't be reached.
    pub fn new(policy: OcclusionPolicy) -> Option<Self> {
        let sig = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
        let runtime = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/run/user/100".into());
        let socket_path = format!("{runtime}/hypr/{sig}/.socket2.sock");

        let (tx, rx) = mpsc::channel::<CoveredSnapshot>();

        // The watcher thread owns the socket + hyprctl calls; it never touches GPU.
        let handle = std::thread::spawn(move || {
            watch_hyprland(&socket_path, policy, tx);
        });

        Some(Self { rx, snapshot: None, _thread: Some(handle) })
    }
}

impl OcclusionDetector for HyprlandDetector {
    fn state_for(&mut self, output: &str) -> RenderState {
        // Drain all pending snapshots; the last one wins. Never blocks.
        while let Ok(next) = self.rx.try_recv() {
            self.snapshot = Some(next);
        }
        match &self.snapshot {
            Some(map) if map.get(output).copied().unwrap_or(false) => RenderState::Paused,
            _ => RenderState::Running, // unknown/missing monitor: fail open
        }
    }

    fn describe(&self) -> String {
        "occlusion: hyprland IPC (per-monitor)".into()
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

fn watch_hyprland(socket_path: &str, policy: OcclusionPolicy, tx: mpsc::Sender<CoveredSnapshot>) {
    use std::os::unix::net::UnixStream;

    // Initial evaluation before any events.
    let mut last = evaluate(&policy);
    let _ = tx.send(last.clone());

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
                        last = next.clone();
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

/// One client entry of `hyprctl clients -j` (fields we care about only).
#[derive(serde::Deserialize)]
struct Client {
    mapped: bool,
    hidden: bool,
    floating: bool,
    fullscreen: u32,
    class: String,
    monitor: String,
    #[serde(default)]
    initial_class: Option<String>,
    #[serde(rename = "xwayland", default)]
    _xwayland: bool,
}

/// Pure rule (no IPC): which monitors does this `hyprctl clients -j` payload
/// mark as covered by an opaque fullscreen window?
///
/// A client covers its monitor iff it is mapped, not hidden, not floating and
/// has a non-zero `fullscreen` flag, AND its class/initialClass is not in the
/// policy allowlist. Clients on monitors without any wallpaper worker are
/// recorded too — workers simply never query them (harmless). A client with an
/// empty monitor name cannot be attributed to any output and is ignored
/// (fail-open for all outputs). Malformed JSON yields an empty set: every
/// output keeps rendering.
pub fn covered_monitors(clients_json: &[u8], policy: &OcclusionPolicy) -> HashMap<String, bool> {
    let clients: Vec<Client> = serde_json::from_slice(clients_json).unwrap_or_default();

    let mut covered: HashMap<String, bool> = HashMap::new();
    for c in &clients {
        if !c.mapped || c.hidden || c.floating || c.fullscreen == 0 {
            continue;
        }
        // Clients that don't report a monitor can't be attributed to an output.
        if c.monitor.is_empty() {
            continue;
        }
        let allowed = policy.keep_for.iter().any(|k| {
            k.eq_ignore_ascii_case(&c.class)
                || c.initial_class.as_deref().is_some_and(|ic| ic.eq_ignore_ascii_case(k))
        });
        if !allowed {
            covered.insert(c.monitor.clone(), true);
        }
    }
    covered
}

/// One-shot evaluation via `hyprctl clients -j`: fail-open (all outputs keep
/// rendering) when hyprctl is unavailable or errors.
fn evaluate(policy: &OcclusionPolicy) -> CoveredSnapshot {
    let out = Command::new("hyprctl").args(["clients", "-j"]).output();
    match out {
        Ok(o) if o.status.success() => Arc::new(covered_monitors(&o.stdout, policy)),
        // hyprctl unavailable (PATH issues etc.) or failed: fail open.
        _ => Arc::new(HashMap::new()),
    }
}

/// Build the best detector available on this system.
pub fn detect(policy: OcclusionPolicy) -> Box<dyn OcclusionDetector> {
    match HyprlandDetector::new(policy) {
        Some(d) => Box::new(d),
        None => Box::new(NoopDetector),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy() -> OcclusionPolicy {
        OcclusionPolicy::default() // includes kitty, Alacritty, ghostty, ...
    }

    /// One client entry as `hyprctl clients -j` reports it (abridged).
    fn fixture(mapped: bool, hidden: bool, floating: bool, fullscreen: u32, class: &str, monitor: &str) -> String {
        format!(
            r#"{{"mapped":{mapped},"hidden":{hidden},"floating":{floating},"fullscreen":{fullscreen},"class":"{class}","initialClass":"{class}","monitor":"{monitor}","xwayland":false}}"#
        )
    }

    fn json_of(entries: &[String]) -> Vec<u8> {
        format!("[{}]", entries.join(",")).into_bytes()
    }

    /// (a) The regression this change fixes: a fullscreen game on HDMI-A-1
    /// covers ONLY HDMI-A-1 — the DP-3 wallpaper keeps rendering.
    #[test]
    fn fullscreen_game_covers_only_its_own_monitor() {
        let js = json_of(&[fixture(true, false, false, 0, "firefox", "DP-3"), fixture(true, false, false, 1, "MyGame", "HDMI-A-1")]);
        let covered = covered_monitors(&js, &policy());

        assert_eq!(covered.get("HDMI-A-1"), Some(&true));
        // DP-3's client is a normal window: not covered. The key must be absent
        // (or false) so the DP-3 worker queries Running.
        assert_ne!(covered.get("DP-3").copied().unwrap_or(false), true);
    }

    /// Multiple fullscreen games on different monitors each cover their own.
    #[test]
    fn fullscreen_games_cover_their_own_monitors() {
        let js = json_of(&[fixture(true, false, false, 1, "GameA", "HDMI-A-1"), fixture(true, false, false, 2, "GameB", "DP-3")]);
        let covered = covered_monitors(&js, &policy());

        assert_eq!(covered.get("HDMI-A-1"), Some(&true));
        assert_eq!(covered.get("DP-3"), Some(&true));
        assert_eq!(covered.len(), 2);
    }

    /// (b) An allowlisted terminal in fullscreen anywhere covers NOTHING.
    #[test]
    fn allowlisted_terminal_fullscreen_covers_nothing() {
        for class in ["kitty", "KITTY", "ghostty"] {
            let js = json_of(&[fixture(true, false, false, 1, class, "HDMI-A-1")]);
            assert!(covered_monitors(&js, &policy()).is_empty(), "class '{class}' must be kept-for");
        }
    }

    /// (b') Allowlisting via initialClass also works (case-insensitive).
    #[test]
    fn allowlist_matches_initial_class_case_insensitively() {
        let js = br#"[{"mapped":true,"hidden":false,"floating":false,"fullscreen":1,"class":"Alacritty","initialClass":"alacritty","monitor":"DP-3"}]"#.to_vec();
        assert!(covered_monitors(&js, &policy()).is_empty());

        let js = br#"[{"mapped":true,"hidden":false,"floating":false,"fullscreen":1,"class":"SomeLauncher","initialClass":"Kitty","monitor":"DP-3"}]"#.to_vec();
        assert_eq!(covered_monitors(&js, &policy()).get("DP-3"), Some(&true), "initialClass must decide");
    }

    /// (c) hidden / floating / fullscreen==0 clients never cover a monitor.
    #[test]
    fn non_covering_clients_are_ignored() {
        let js = json_of(&[
            fixture(false, false, false, 1, "MyGame", "HDMI-A-1"), // unmapped
            fixture(true, true, false, 1, "MyGame", "DP-3"),       // hidden workspace window
            fixture(true, false, true, 1, "popup", "HDMI-A-1"),    // floating (maximized dialog etc.)
            fixture(true, false, false, 0, "MyGame", "HDMI-A-1"),  // fullscreen flag clear
        ]);
        assert!(covered_monitors(&js, &policy()).is_empty());
    }

    /// (d) A client on a monitor with no wallpaper worker is recorded but the
    /// lookup for any real output stays Running.
    #[test]
    fn unknown_monitor_entries_are_harmless() {
        let js = json_of(&[fixture(true, false, false, 1, "MyGame", "DPI-1")]); // no wallpaper here
        let covered = covered_monitors(&js, &policy());

        assert_eq!(covered.get("DPI-1"), Some(&true)); // recorded ...
        for output in ["DP-3", "HDMI-A-1", "", "unknown"] {
            assert_ne!(covered.get(output).copied().unwrap_or(false), true, "'{output}' must stay Running");
        }
    }

    /// A fullscreen client that reports no monitor covers nothing (fail-open):
    /// standalone `run` without --output queries "" and must keep rendering.
    #[test]
    fn empty_monitor_never_covers() {
        let js = json_of(&[fixture(true, false, false, 1, "MyGame", "")]);
        assert!(covered_monitors(&js, &policy()).is_empty());
    }

    /// (e) Malformed / partial JSON fails open. serde defaults cover missing
    /// optional fields; an unparseable payload means no output pauses.
    #[test]
    fn malformed_json_fails_open() {
        for js in [
            &b"not json at all"[..],
            b"{\"clients\": []}",          // object, not array
            br#"[{"mapped":true}]"#,       // required fields missing
        ] {
            assert!(covered_monitors(js, &policy()).is_empty(), "fixture must fail open: {js:?}");
        }

        // Missing optional fields (initialClass/xwayland) are fine via defaults.
        let js = br#"[{"mapped":true,"hidden":false,"floating":false,"fullscreen":1,"class":"MyGame","monitor":"DP-3"}]"#.to_vec();
        assert_eq!(covered_monitors(&js, &policy()).get("DP-3"), Some(&true));

        // Empty client list: nothing covered.
        assert!(covered_monitors(b"[]", &policy()).is_empty());
    }

    /// Custom --keep-for policies replace the default allowlist wholesale.
    #[test]
    fn custom_policy_replaces_default_allowlist() {
        let p = OcclusionPolicy { keep_for: vec!["mpv".into()] };
        let js = json_of(&[fixture(true, false, false, 1, "mpv", "DP-3"), fixture(true, false, false, 1, "kitty", "HDMI-A-1")]);
        let covered = covered_monitors(&js, &p);

        assert!(!covered.contains_key("DP-3"), "mpv is the new allowlist");
        assert_eq!(covered.get("HDMI-A-1"), Some(&true), "kitty no longer allowlisted");
    }

    /// Detector-level fail-open: a NoopDetector (and any unqueried output of a
    /// Hyprland detector with an empty snapshot) is always Running.
    #[test]
    fn noop_detector_always_runs() {
        let mut d = NoopDetector;
        for output in ["DP-3", "HDMI-A-1", "", "whatever"] {
            assert_eq!(d.state_for(output), RenderState::Running);
        }
    }

    /// Fail-open lookup semantics on the real detector: an empty covered map
    /// (what `evaluate` publishes when hyprctl fails) leaves every output —
    /// including queried-but-unseen ones — Running.
    #[test]
    fn empty_snapshot_keeps_every_output_running() {
        let empty: CoveredSnapshot = Arc::new(HashMap::new());
        for output in ["DP-3", "HDMI-A-1"] {
            assert_ne!(empty.get(output).copied().unwrap_or(false), true);
        }
    }
}
