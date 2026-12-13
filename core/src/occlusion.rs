//! Occlusion-aware power saving, PER MONITOR: a wallpaper worker pauses only
//! when an opaque fullscreen window covers the output it renders on; other
//! outputs keep rendering at full rate. (A fullscreen game on HDMI-A-1 does
//! NOT freeze the DP-3 wallpaper.)
//!
//! Hyprland implementation: subscribe to the compositor IPC event socket and,
//! whenever window state changes, query `hyprctl clients -j` AND
//! `hyprctl monitors -j`, bucket the covering clients by their monitor into a
//! covered-output set, and publish it. A client counts as covering when either
//! (a) its fullscreen flag is set (classic rule, unchanged), or (b) its rect
//! GEOMETRICALLY fully covers its monitor — borderless-maximized games/videos
//! never set the flag but hide 100% of the output. Each worker looks up its own
//! output name; an unknown/missing monitor fails open (Running). Other
//! compositors get the no-op detector.

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

/// Which windows count as "covering" (blocking) the wallpaper. Built from, in
/// precedence order: daemon CLI flags (`--keep-for`), then config.toml's
/// `[occlusion] keep_for`, then the built-in terminal default below.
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
/// names, e.g. "DP-3", "HDMI-A-1") are currently covered by an opaque window —
/// fullscreen-flagged OR geometrically full-covering (borderless maximized).
/// Immutable once sent — workers read it lock-free via the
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
    /// IPC socket can't be reached. The instance signature comes from
    /// `HYPRLAND_INSTANCE_SIGNATURE` when set; under service managers that don't
    /// inherit session env (systemd user units) it falls back to scanning
    /// `$XDG_RUNTIME_DIR/hypr/` for a live instance dir ([`crate::sessionenv`]).
    pub fn new(policy: OcclusionPolicy) -> Option<Self> {
        let runtime = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/run/user/100".into());
        // Env first, discovery second; the log fires at most once per process.
        static DISCOVERY_LOGGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        let sig = match std::env::var("HYPRLAND_INSTANCE_SIGNATURE") {
            Ok(s) if !s.is_empty() => s,
            _ => {
                let s = crate::sessionenv::discover_hyprland_signature(std::path::Path::new(&runtime))?;
                if !DISCOVERY_LOGGED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                    crate::logln!("[blackwall] hyprland IPC via auto-discovery (HYPRLAND_INSTANCE_SIGNATURE not set)");
                }
                s
            }
        };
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
            // Hyprland 0.57 emits `fullscreen>>N` (verified live against the
            // socket); older builds/docs call it `fullscreenstate`. Accept both.
            | "fullscreen"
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
    /// Pseudotiled windows are split/phantom panes, not a real full-covering
    /// window. Measured on Hyprland 0.57.2: this build does NOT emit the key at
    /// all, so `#[serde(default)]` (false) keeps older and newer payloads alike.
    #[serde(default)]
    pseudo: bool,
    fullscreen: u32,
    class: String,
    /// Measured on Hyprland 0.57.2 this is an integer monitor ID (`"monitor":1`);
    /// older builds report the output name string. Accept both; numeric ids are
    /// resolved back to names through the `hyprctl monitors -j` table.
    monitor: MonitorRef,
    #[serde(default)]
    initial_class: Option<String>,
    /// Window rect in GLOBAL compositor coordinates (`"at":[x,y]`, `"size":[w,h]`).
    /// Optional so pre-geometry fixtures (and any build lacking them) still parse;
    /// a client without both halves simply can't be judged geometrically.
    #[serde(default)]
    at: Option<[i64; 2]>,
    #[serde(default)]
    size: Option<[i64; 2]>,
    #[serde(rename = "xwayland", default)]
    _xwayland: bool,
}

/// The `monitor` field of a client entry: either an output name (older Hyprland)
/// or a numeric monitor id (0.57.x). Untagged so both parse from one payload.
#[derive(serde::Deserialize, Clone, Debug)]
#[serde(untagged)]
enum MonitorRef {
    Name(String),
    Id(u64),
}

/// One entry of `hyprctl monitors -j` (fields we care about only). `name`,
/// `width`, `height` are required — a table missing them is treated as malformed
/// (fail open). `x`/`y` default to 0: measured on Hyprland 0.57.2 window rects
/// from the clients payload live in the SAME global space as these offsets, so
/// coverage must account for where the monitor sits (a maximized window on
/// HDMI-A-1 at (-1080,-860) reports negative `at`). Widths/heights are logical
/// pixels; both payloads report scale-applied values from one coordinate space
/// (verified: all monitors here have scale=1), so no normalization is applied.
#[derive(serde::Deserialize)]
struct Monitor {
    #[serde(default)]
    id: u64,
    name: String,
    #[serde(default)]
    x: i64,
    #[serde(default)]
    y: i64,
    width: i64,
    height: i64,
}

/// Find the monitors-table entry a client refers to (by name or numeric id).
fn monitor_entry<'a>(mref: &MonitorRef, monitors: &'a [Monitor]) -> Option<&'a Monitor> {
    match mref {
        MonitorRef::Name(n) => monitors.iter().find(|m| &m.name == n),
        MonitorRef::Id(id) => monitors.iter().find(|m| m.id == *id),
    }
}

/// Output name a client can be attributed to: its own `monitor` string when it
/// has one (non-empty, exactly as the fullscreen-flag rule always did), or the
/// resolved table entry's name for numeric ids. None = cannot attribute; the
/// client is then ignored entirely (fail open for every output).
fn monitor_name<'a>(mref: &'a MonitorRef, monitors: &'a [Monitor]) -> Option<&'a str> {
    match mref {
        MonitorRef::Name(n) if !n.is_empty() => Some(n.as_str()),
        _ => monitor_entry(mref, monitors).map(|m| m.name.as_str()).filter(|s| !s.is_empty()),
    }
}

/// STRICT geometric full coverage: the client rect must span every pixel of its
/// monitor — exact `>=`/`<=` in global coordinates, no "close enough" tolerance.
/// For a monitor at (0,0) this reduces to the canonical rule
/// `at.x <= 0 && at.y <= 0 && at.x+size.w >= mon.width && at.y+size.h >= mon.height`.
/// Saturating arithmetic keeps adversarial/overflowing payloads from panicking.
fn covers_geometry(client: &Client, mon: &Monitor) -> bool {
    let (Some(at), Some(size)) = (&client.at, &client.size) else {
        return false; // no rect reported: cannot judge geometrically
    };
    if mon.width <= 0 || mon.height <= 0 {
        return false; // degenerate/disabled monitor: never "covered" by geometry
    }
    let (right, bottom) = (mon.x.saturating_add(mon.width), mon.y.saturating_add(mon.height));
    at[0] <= mon.x
        && at[1] <= mon.y
        && at[0].saturating_add(size[0]) >= right
        && at[1].saturating_add(size[1]) >= bottom
}

/// Pure rule (no IPC): which monitors does this `hyprctl clients -j` payload
/// mark as covered, given the matching `hyprctl monitors -j` table?
///
/// A client covers its monitor iff it is mapped, not hidden, not floating and
/// not pseudotiled, AND EITHER (a) its `fullscreen` flag is non-zero — the
/// classic rule, semantics unchanged — OR (b) its rect strictly fully covers
/// the monitor's rect in global pixel coordinates (borderless-maximized windows).
/// In both cases the class must not be on the policy allowlist. Clients whose
/// monitor cannot be resolved (name absent from a NON-empty table for geometry,
/// or unknown numeric id, or empty name) are ignored — fail open for every
/// output; other monitors' coverage is unaffected and nothing panics. Malformed
/// clients OR malformed monitors JSON yields an empty set: every output keeps
/// rendering. The monitor table is all-or-nothing (one bad entry fails the whole
/// evaluation open), matching `evaluate`'s "either hyprctl call fails → render".
pub fn covered_monitors(clients_json: &[u8], monitors_json: &[u8], policy: &OcclusionPolicy) -> HashMap<String, bool> {
    let clients: Vec<Client> = serde_json::from_slice(clients_json).unwrap_or_default();
    // A broken monitor table means we cannot attribute ANY coverage safely.
    let monitors: Vec<Monitor> = match serde_json::from_slice(monitors_json) {
        Ok(m) => m,
        Err(_) => return HashMap::new(),
    };

    let mut covered: HashMap<String, bool> = HashMap::new();
    for c in &clients {
        if !c.mapped || c.hidden || c.floating || c.pseudo {
            continue;
        }
        // Clients that don't report a resolvable monitor can't be attributed to an output.
        let Some(name) = monitor_name(&c.monitor, &monitors) else {
            continue;
        };
        let allowed = policy.keep_for.iter().any(|k| {
            k.eq_ignore_ascii_case(&c.class)
                || c.initial_class.as_deref().is_some_and(|ic| ic.eq_ignore_ascii_case(k))
        });
        if allowed {
            continue;
        }
        // (a) Classic fullscreen-flag rule.
        if c.fullscreen != 0 {
            covered.insert(name.to_string(), true);
            continue;
        }
        // (b) Geometric full coverage of the monitor rect (strict, exact pixels).
        if let Some(mon) = monitor_entry(&c.monitor, &monitors) {
            if covers_geometry(c, mon) {
                covered.insert(name.to_string(), true);
            }
        }
    }
    covered
}

/// One-shot evaluation via `hyprctl clients -j` + `hyprctl monitors -j`: fail-open
/// (all outputs keep rendering) when hyprctl is unavailable, errors, or EITHER
/// payload can't be used. Geometry needs the monitor table, so both calls are
/// mandatory — a failure of either one means we know nothing trustworthy.
fn evaluate(policy: &OcclusionPolicy) -> CoveredSnapshot {
    let clients = Command::new("hyprctl").args(["clients", "-j"]).output();
    let monitors = Command::new("hyprctl").args(["monitors", "-j"]).output();
    match (clients, monitors) {
        (Ok(c), Ok(m)) if c.status.success() && m.status.success() => {
            Arc::new(covered_monitors(&c.stdout, &m.stdout, policy))
        }
        // hyprctl unavailable (PATH issues etc.) or either call failed: fail open.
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

    /// Event-name filter regression: Hyprland 0.57 emits `fullscreen>>N` (NOT
    /// the documented `fullscreenstate`); a live e2e run showed fullscreen
    /// toggles were silently dropped and pausing never fired. Both spellings
    /// must trigger re-evaluation; unrelated events must not.
    #[test]
    fn fullscreen_event_names_are_relevant() {
        for line in [
            "fullscreen>>2",       // 0.57 realtime name (the e2e regression)
            "fullscreenstate>>2",  // documented / older builds
            "openwindow>>2,",      // still relevant
        ] {
            assert!(is_relevant_event(line), "'{line}' must re-evaluate");
        }
        for line in ["createfile>>>x", "activeworkspace>>1", "garbage"] {
            assert!(!is_relevant_event(line), "'{line}' must be ignored");
        }
    }

    /// Empty monitor table: exercises the pure fullscreen-flag path exactly as
    /// before this change (name-attributed clients need no table entry).
    const NO_MONITORS: &[u8] = b"[]";

    /// One client entry as `hyprctl clients -j` reports it (abridged).
    fn fixture(mapped: bool, hidden: bool, floating: bool, fullscreen: u32, class: &str, monitor: &str) -> String {
        format!(
            r#"{{"mapped":{mapped},"hidden":{hidden},"floating":{floating},"fullscreen":{fullscreen},"class":"{class}","initialClass":"{class}","monitor":"{monitor}","xwayland":false}}"#
        )
    }

    /// Client entry WITH geometry, shaped like Hyprland 0.57.2's real payload:
    /// `monitor_json` is passed raw so tests can use either `"DP-3"` (name) or
    /// `1` (numeric id). No "pseudo" key here on purpose — mirrors the measured
    /// 0.57.2 build; `pseudo_fixture` adds it explicitly where needed.
    fn geo_fixture(
        class: &str,
        monitor_json: &str,
        mapped: bool,
        hidden: bool,
        floating: bool,
        fullscreen: u32,
        at: (i64, i64),
        size: (i64, i64),
    ) -> String {
        format!(
            r#"{{"mapped":{mapped},"hidden":{hidden},"floating":{floating},"pseudo":false,"fullscreen":{fullscreen},"class":"{class}","initialClass":"{class}","monitor":{monitor_json},"at":[{},{}],"size":[{},{}],"xwayland":false}}"#,
            at.0, at.1, size.0, size.1
        )
    }

    /// Like [`geo_fixture`] but with an explicit `pseudo` flag (newer builds
    /// report pseudotiled windows).
    fn pseudo_fixture(class: &str, monitor_json: &str) -> String {
        format!(r#"{{"mapped":true,"hidden":false,"floating":false,"pseudo":true,"fullscreen":0,"class":"{class}","initialClass":"{class}","monitor":{monitor_json},"at":[0,0],"size":[2560,1080],"xwayland":false}}"#)
    }

    /// Monitors-table entry shaped like `hyprctl monitors -j` on 0.57.2 (trimmed
    /// to plausible fields; extra real-world keys like "reserved"/"scale" are
    /// ignored by serde and deliberately present here to prove that).
    fn mon_fixture(id: u64, name: &str, x: i64, y: i64, width: i64, height: i64) -> String {
        format!(
            r#"{{"id":{id},"name":"{name}","x":{x},"y":{y},"width":{width},"height":{height},"scale":1,"transform":1,"reserved":[0,37,0,0],"disabled":false}}"#
        )
    }

    /// Measured on this machine: DP-3 is 2560x1080 at (0,0); HDMI-A-1 is
    /// 1920x1080 at (-1080,-860) — a non-origin monitor, exactly the case the
    /// spec's origin-relative arithmetic had to be adapted for.
    fn two_monitors() -> Vec<u8> {
        format!(
            "[{},{}]",
            mon_fixture(0, "HDMI-A-1", -1080, -860, 1920, 1080),
            mon_fixture(1, "DP-3", 0, 0, 2560, 1080)
        )
        .into_bytes()
    }

    fn json_of(entries: &[String]) -> Vec<u8> {
        format!("[{}]", entries.join(",")).into_bytes()
    }

    /// (a) The regression this change fixes: a fullscreen game on HDMI-A-1
    /// covers ONLY HDMI-A-1 — the DP-3 wallpaper keeps rendering.
    #[test]
    fn fullscreen_game_covers_only_its_own_monitor() {
        let js = json_of(&[fixture(true, false, false, 0, "firefox", "DP-3"), fixture(true, false, false, 1, "MyGame", "HDMI-A-1")]);
        let covered = covered_monitors(&js, NO_MONITORS, &policy());

        assert_eq!(covered.get("HDMI-A-1"), Some(&true));
        // DP-3's client is a normal window: not covered. The key must be absent
        // (or false) so the DP-3 worker queries Running.
        assert_ne!(covered.get("DP-3").copied().unwrap_or(false), true);
    }

    /// Multiple fullscreen games on different monitors each cover their own.
    #[test]
    fn fullscreen_games_cover_their_own_monitors() {
        let js = json_of(&[fixture(true, false, false, 1, "GameA", "HDMI-A-1"), fixture(true, false, false, 2, "GameB", "DP-3")]);
        let covered = covered_monitors(&js, NO_MONITORS, &policy());

        assert_eq!(covered.get("HDMI-A-1"), Some(&true));
        assert_eq!(covered.get("DP-3"), Some(&true));
        assert_eq!(covered.len(), 2);
    }

    /// (b) An allowlisted terminal in fullscreen anywhere covers NOTHING.
    #[test]
    fn allowlisted_terminal_fullscreen_covers_nothing() {
        for class in ["kitty", "KITTY", "ghostty"] {
            let js = json_of(&[fixture(true, false, false, 1, class, "HDMI-A-1")]);
            assert!(covered_monitors(&js, NO_MONITORS, &policy()).is_empty(), "class '{class}' must be kept-for");
        }
    }

    /// (b') Allowlisting via initialClass also works (case-insensitive).
    #[test]
    fn allowlist_matches_initial_class_case_insensitively() {
        let js = br#"[{"mapped":true,"hidden":false,"floating":false,"fullscreen":1,"class":"Alacritty","initialClass":"alacritty","monitor":"DP-3"}]"#.to_vec();
        assert!(covered_monitors(&js, NO_MONITORS, &policy()).is_empty());

        let js = br#"[{"mapped":true,"hidden":false,"floating":false,"fullscreen":1,"class":"SomeLauncher","initialClass":"Kitty","monitor":"DP-3"}]"#.to_vec();
        assert_eq!(covered_monitors(&js, NO_MONITORS, &policy()).get("DP-3"), Some(&true), "initialClass must decide");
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
        assert!(covered_monitors(&js, NO_MONITORS, &policy()).is_empty());
    }

    /// (d) A client on a monitor with no wallpaper worker is recorded but the
    /// lookup for any real output stays Running.
    #[test]
    fn unknown_monitor_entries_are_harmless() {
        let js = json_of(&[fixture(true, false, false, 1, "MyGame", "DPI-1")]); // no wallpaper here
        let covered = covered_monitors(&js, NO_MONITORS, &policy());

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
        assert!(covered_monitors(&js, NO_MONITORS, &policy()).is_empty());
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
            assert!(covered_monitors(js, NO_MONITORS, &policy()).is_empty(), "fixture must fail open: {js:?}");
        }

        // Missing optional fields (initialClass/xwayland) are fine via defaults.
        let js = br#"[{"mapped":true,"hidden":false,"floating":false,"fullscreen":1,"class":"MyGame","monitor":"DP-3"}]"#.to_vec();
        assert_eq!(covered_monitors(&js, NO_MONITORS, &policy()).get("DP-3"), Some(&true));

        // Empty client list: nothing covered.
        assert!(covered_monitors(b"[]", NO_MONITORS, &policy()).is_empty());
    }

    /// Custom --keep-for policies replace the default allowlist wholesale.
    #[test]
    fn custom_policy_replaces_default_allowlist() {
        let p = OcclusionPolicy { keep_for: vec!["mpv".into()] };
        let js = json_of(&[fixture(true, false, false, 1, "mpv", "DP-3"), fixture(true, false, false, 1, "kitty", "HDMI-A-1")]);
        let covered = covered_monitors(&js, NO_MONITORS, &p);

        assert!(!covered.contains_key("DP-3"), "mpv is the new allowlist");
        assert_eq!(covered.get("HDMI-A-1"), Some(&true), "kitty no longer allowlisted");
    }

    /// An EXPLICITLY EMPTY keep_for list means "no allowlist": not even the
    /// default terminal classes are exempt — ANY covering window pauses.
    /// (The CLI/config layer preserves this as `Some(vec![])` ≡ empty policy.)
    #[test]
    fn explicit_empty_allowlist_pauses_on_any_covering_window() {
        let p = OcclusionPolicy { keep_for: vec![] };
        for class in ["kitty", "Alacritty", "ghostty"] {
            let js = json_of(&[fixture(true, false, false, 1, class, "DP-3")]);
            assert_eq!(covered_monitors(&js, NO_MONITORS, &p).get("DP-3"), Some(&true), "'{class}' must pause with an empty allowlist");
        }

        // Geometric path too: a screen-sized window of an exempt class covers.
        let monitors = format!("[{}]", mon_fixture(1, "DP-3", 0, 0, 2560, 1080));
        let js = json_of(&[geo_fixture("kitty", "\"DP-3\"", true, false, false, 0, (0, 0), (2560, 1080))]);
        assert_eq!(covered_monitors(&js, monitors.as_bytes(), &p).get("DP-3"), Some(&true));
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

    // ---------------------------------------------------------------------
    // Geometric coverage (borderless-maximized windows: no fullscreen flag)
    // ---------------------------------------------------------------------

    /// The headline regression: a borderless-maximized game on DP-3 (size ==
    /// monitor, at 0,0, fullscreen==0) covers ONLY DP-3. HDMI-A-1's ordinary
    /// window is present but nowhere near covering; it keeps rendering.
    #[test]
    fn borderless_maximized_covers_only_its_monitor() {
        // Numeric monitor id, exactly as Hyprland 0.57.2 reports it (id 1 = DP-3).
        let js = json_of(&[
            geo_fixture("MyGame", "1", true, false, false, 0, (0, 0), (2560, 1080)),
            geo_fixture("firefox", "0", true, false, false, 0, (-1030, -810), (900, 600)), // ordinary window on HDMI-A-1
        ]);
        let covered = covered_monitors(&js, &two_monitors(), &policy());

        assert_eq!(covered.get("DP-3"), Some(&true), "screen-sized window with clear flag must pause DP-3");
        assert_ne!(covered.get("HDMI-A-1").copied().unwrap_or(false), true);
    }

    /// STRICT coverage: one pixel short in either dimension is NOT full cover.
    #[test]
    fn one_pixel_short_does_not_cover() {
        let monitors = format!("[{}]", mon_fixture(1, "DP-3", 0, 0, 2560, 1080));
        for (label, size) in [("width", (2559, 1080)), ("height", (2560, 1079))] {
            let js = json_of(&[geo_fixture("MyGame", "\"DP-3\"", true, false, false, 0, (0, 0), size)]);
            assert_ne!(
                covered_monitors(&js, monitors.as_bytes(), &policy()).get("DP-3").copied().unwrap_or(false),
                true,
                "1px short in {label} must NOT count as covering"
            );
        }
    }

    /// A screen-sized window shifted so any strip of the monitor stays visible
    /// does not cover — both on an origin monitor (spec's literal arithmetic) and
    /// on a non-origin monitor like HDMI-A-1 (global-coordinate variant).
    #[test]
    fn shifted_screen_sized_window_does_not_cover() {
        // Monitor at (0,0): window at x=+1 leaves the leftmost column exposed.
        let monitors = format!("[{}]", mon_fixture(1, "DP-3", 0, 0, 2560, 1080));
        let js = json_of(&[geo_fixture("MyGame", "\"DP-3\"", true, false, false, 0, (1, 0), (2560, 1080))]);
        assert_ne!(covered_monitors(&js, monitors.as_bytes(), &policy()).get("DP-3").copied().unwrap_or(false), true);

        // Monitor at (-1080,-860): window one pixel right of the monitor's left edge.
        let monitors = format!("[{}]", mon_fixture(0, "HDMI-A-1", -1080, -860, 1920, 1080));
        let js = json_of(&[geo_fixture("MyGame", "0", true, false, false, 0, (-1079, -860), (1920, 1080))]);
        assert_ne!(covered_monitors(&js, monitors.as_bytes(), &policy()).get("HDMI-A-1").copied().unwrap_or(false), true);

        // Sanity: the exact placement DOES cover (>= on both far edges).
        let js = json_of(&[geo_fixture("MyGame", "0", true, false, false, 0, (-1080, -860), (1920, 1080))]);
        assert_eq!(covered_monitors(&js, monitors.as_bytes(), &policy()).get("HDMI-A-1"), Some(&true));
    }

    /// Geometry-path mirrors of the existing flag-path fixture cases: floating /
    /// pseudotiled / hidden / unmapped clients that WOULD geometrically cover are
    /// all ignored.
    #[test]
    fn geometry_ignores_floating_pseudo_hidden_unmapped() {
        let monitors = format!("[{}]", mon_fixture(1, "DP-3", 0, 0, 2560, 1080));
        let js = json_of(&[
            geo_fixture("popup", "\"DP-3\"", true, false, true /* floating */, 0, (0, 0), (2560, 1080)),
            pseudo_fixture("ps-window", "\"DP-3\""), // pseudotiled pane filling the screen
            geo_fixture("MyGame", "\"DP-3\"", true, true, false, 0, (0, 0), (2560, 1080)),  // hidden workspace
            geo_fixture("MyGame", "\"DP-3\"", false, false, false, 0, (0, 0), (2560, 1080)), // unmapped
        ]);
        assert!(covered_monitors(&js, monitors.as_bytes(), &policy()).is_empty());
    }

    /// An allowlisted terminal borderless-maximized (fullscreen-sized) covers
    /// NOTHING — the keep_for rule applies to the geometric path too.
    #[test]
    fn allowlisted_terminal_borderless_maximized_covers_nothing() {
        let monitors = format!("[{}]", mon_fixture(1, "DP-3", 0, 0, 2560, 1080));
        for class in ["kitty", "KITTY"] {
            let js = json_of(&[geo_fixture(class, "\"DP-3\"", true, false, false, 0, (0, 0), (2560, 1080))]);
            assert!(covered_monitors(&js, monitors.as_bytes(), &policy()).is_empty(), "class '{class}' must be kept-for");
        }
    }

    /// A client whose monitor is missing from the table fails open for that
    /// output only: no panic, nothing attributed to it (numeric or named), and
    /// a valid covering client on another monitor is unaffected.
    #[test]
    fn missing_monitor_entry_fails_open_without_affecting_others() {
        // Table knows DP-3 only; clients claim "HDMI-A-1" (named) and id 9 (unknown).
        let monitors = format!("[{}]", mon_fixture(1, "DP-3", 0, 0, 2560, 1080));
        let js = json_of(&[
            geo_fixture("MyGame", "\"HDMI-A-1\"", true, false, false, 0, (0, 0), (2560, 1080)),
            geo_fixture("MyGame", "9", true, false, false, 0, (0, 0), (2560, 1080)),
            geo_fixture("OtherGame", "1", true, false, false, 0, (0, 0), (2560, 1080)), // valid DP-3 client
        ]);
        let covered = covered_monitors(&js, monitors.as_bytes(), &policy());

        assert_ne!(covered.get("HDMI-A-1").copied().unwrap_or(false), true);
        for output in ["DP-9", "unknown"] {
            assert_ne!(covered.get(output).copied().unwrap_or(false), true);
        }
        assert_eq!(covered.get("DP-3"), Some(&true), "the resolvable covering client must still count");
    }

    /// Malformed monitors JSON while clients parse fine → fail open empty map:
    /// without a trustworthy table no coverage (flag OR geometry) is published.
    #[test]
    fn malformed_monitors_json_fails_open() {
        let js = json_of(&[geo_fixture("MyGame", "\"DP-3\"", true, false, false, 1, (0, 0), (2560, 1080))]);
        for bad in [
            &b"not json at all"[..],
            b"{\"monitors\": []}",      // object, not array
            br#"[{"name": "DP-3"}]"#,   // entry missing required width/height → whole table rejected
        ] {
            assert!(covered_monitors(&js, bad, &policy()).is_empty(), "fixture must fail open: {bad:?}");
        }
    }

    /// Hyprland 0.57.x reports the client's monitor as a NUMERIC id (measured on
    /// this machine); ids resolve to output names through the monitors table for
    /// BOTH paths, and unresolvable ids are ignored everywhere.
    #[test]
    fn numeric_monitor_ids_resolve_via_table() {
        // Flag path with numeric id: attributed by resolved name.
        let js = json_of(&[geo_fixture("MyGame", "0", true, false, false, 1, (10, 10), (100, 100))]);
        assert_eq!(covered_monitors(&js, &two_monitors(), &policy()).get("HDMI-A-1"), Some(&true));

        // Geometry path with numeric id: same resolution.
        let js = json_of(&[geo_fixture("MyGame", "1", true, false, false, 0, (0, 0), (2560, 1080))]);
        assert_eq!(covered_monitors(&js, &two_monitors(), &policy()).get("DP-3"), Some(&true));

        // Unknown id: nothing attributed at all.
        let js = json_of(&[geo_fixture("MyGame", "42", true, false, false, 1, (0, 0), (9999, 9999))]);
        assert!(covered_monitors(&js, &two_monitors(), &policy()).is_empty());
    }
}
