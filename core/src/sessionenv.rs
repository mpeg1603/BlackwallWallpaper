//! Session-environment auto-discovery for headless starts (e.g. a systemd user
//! unit, which does NOT inherit `WAYLAND_DISPLAY` / `HYPRLAND_INSTANCE_SIGNATURE`).
//!
//! Everything here is a pure filesystem scan of `$XDG_RUNTIME_DIR`: callers try
//! the environment first and only fall back to these when the vars are unset or
//! unusable — so an explicit env override always wins. Helpers take the runtime
//! dir as a parameter (no global reads) so they stay unit-testable against a
//! hand-made tree; [`crate::config::socket_path`]-style callers resolve it from
//! `$XDG_RUNTIME_DIR` themselves.

use std::path::Path;

/// True when `p` looks like a live IPC endpoint we could plausibly talk to: an
/// existing Unix-domain socket or regular file. Hyprland's `.socket2.sock` and
/// wlroots' `wayland-N` are AF_UNIX sockets on disk (S_IFSOCK, verified against
/// a real session) — NOT regular files — so both types count; anything else
/// (dirs, device nodes…) is ignored.
fn is_live_endpoint(p: &Path) -> bool {
    use std::os::unix::fs::FileTypeExt;
    std::fs::metadata(p).is_ok_and(|m| m.is_file() || m.file_type().is_socket())
}

/// Find a live Hyprland IPC instance under `<runtime>/hypr/`: scans the entry
/// dirs for one containing a `.socket2.sock` endpoint and returns its instance
/// name (the value `HYPRLAND_INSTANCE_SIGNATURE` would hold). Several instances
/// can qualify — e.g. stale dirs from crashed compositors linger — so the pick
/// is deterministic (sorted names, first wins); ambiguity is acceptable because
/// callers only use this as a FALLBACK and an explicit env var always wins.
pub fn discover_hyprland_signature(runtime_dir: &Path) -> Option<String> {
    let hypr = runtime_dir.join("hypr");
    let mut candidates: Vec<String> = std::fs::read_dir(&hypr)
        .ok()?
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|name| is_live_endpoint(&hypr.join(name).join(".socket2.sock")))
        .collect();
    candidates.sort(); // deterministic tie-break (see docs above)
    candidates.into_iter().next()
}

/// Find the compositor's Wayland display socket under `<runtime>`: scans for
/// entries named exactly `wayland-<digits>` that are live endpoints and prefers
/// the LOWEST-numbered one (Hyprland/wlroots convention starts at wayland-1 on
/// a fresh session). Returns e.g. `"wayland-0"` / `"wayland-1"`. Sibling files
/// like `wayland-1.lock` or other apps' sockets sharing the prefix are ignored —
/// only the exact numeric form parses. Same deterministic-fallback caveat as
/// [`discover_hyprland_signature`]: env wins when set.
pub fn discover_wayland_display(runtime_dir: &Path) -> Option<String> {
    let mut best: Option<(u32, String)> = None;
    for entry in std::fs::read_dir(runtime_dir).ok()?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        // Exact `wayland-<digits>` only — "wayland-" is the whole prefix and the
        // suffix must parse as a number (rejects wayland-1.lock, -foo.sock, ...).
        let Some(num) = name.strip_prefix("wayland-").and_then(|n| n.parse::<u32>().ok()) else {
            continue;
        };
        if !is_live_endpoint(&entry.path()) {
            continue;
        }
        if best.as_ref().is_none_or(|(b, _)| num < *b) {
            best = Some((num, name));
        }
    }
    best.map(|(_, name)| name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Unique scratch root per test under the system temp dir (tests run in
    /// parallel threads); removed on drop so repeated runs start clean.
    struct Scratch(std::path::PathBuf);
    impl Scratch {
        fn new(tag: &str) -> Self {
            let pid = std::process::id();
            let mut p = std::env::temp_dir();
            p.push(format!("blackwall-sessionenv-{tag}-{pid}"));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Create a listening AF_UNIX socket at `path` (what real compositors leave
    /// on disk). Returned listener is dropped immediately — the inode survives
    /// unlink only while a listener lives, so we keep it alive in the caller.
    fn make_socket(path: &Path) -> std::os::unix::net::UnixListener {
        if path.exists() {
            let _ = std::fs::remove_file(path);
        }
        std::os::unix::net::UnixListener::bind(path).expect("bind unix socket in scratch dir")
    }

    // ------------------------ hyprland signature ------------------------------

    #[test]
    fn hypr_discovery_none_without_runtime_tree() {
        let s = Scratch::new("hypr-empty");
        assert_eq!(discover_hyprland_signature(&s.0), None);
    }

    #[test]
    fn hypr_discovery_finds_live_instance_dir() {
        let s = Scratch::new("hypr-live");
        std::fs::create_dir_all(s.0.join("hypr/11cb4f5a8b9c")).unwrap();
        // Unrelated file in the instance dir must not confuse the scan; a plain
        // regular .socket2.sock also counts (lenient endpoint check).
        std::fs::write(s.0.join("hypr/11cb4f5a8b9c/hyprland.log"), b"x").unwrap();
        let liveness = make_socket(&s.0.join("hypr/11cb4f5a8b9c/.socket2.sock"));

        assert_eq!(discover_hyprland_signature(&s.0).as_deref(), Some("11cb4f5a8b9c"));
        drop(liveness);
    }

    #[test]
    fn hypr_discovery_ignores_dirs_without_socket_and_picks_sorted_first() {
        let s = Scratch::new("hypr-multi");
        // Stale instance (no socket), a non-instance file, plus two live ones:
        // deterministic pick must be the sorted-first LIVE name ("aaa...", not "zzz...").
        std::fs::create_dir_all(s.0.join("hypr/stale-no-socket")).unwrap();
        std::fs::create_dir_all(s.0.join("hypr/zzz9")).unwrap();
        std::fs::create_dir_all(s.0.join("hypr/aaa1")).unwrap();
        std::fs::write(s.0.join("hypr/not-a-dir"), b"x").unwrap();
        let live_z = make_socket(&s.0.join("hypr/zzz9/.socket2.sock"));
        let live_a = make_socket(&s.0.join("hypr/aaa1/.socket2.sock"));

        assert_eq!(discover_hyprland_signature(&s.0).as_deref(), Some("aaa1"), "sorted-first among live candidates");
        drop(live_z);
        drop(live_a);
    }

    // --------------------------- wayland display ------------------------------

    #[test]
    fn wayland_discovery_none_without_sockets() {
        let s = Scratch::new("wl-empty");
        assert_eq!(discover_wayland_display(&s.0), None);
    }

    #[test]
    fn wayland_discovery_prefers_lowest_number_and_ignores_lookalikes() {
        let s = Scratch::new("wl-multi");
        // Lookalikes that must NEVER be picked (a real runtime dir contains the
        // first two — a stray wallpaper daemon's socket and its lock file):
        std::fs::write(s.0.join("wayland-1.lock"), b"").unwrap();
        let decoy = make_socket(&s.0.join("wayland-1-awww-daemon.sock"));
        // wayland-x / wayland- / non-matching names:
        std::fs::create_dir_all(s.0.join("wayland-dir")).unwrap();

        let w3 = make_socket(&s.0.join("wayland-3"));
        let w1 = make_socket(&s.0.join("wayland-1"));
        let _w2_plain_file = std::fs::File::create(s.0.join("wayland-2")).unwrap();

        assert_eq!(discover_wayland_display(&s.0).as_deref(), Some("wayland-1"), "lowest-numbered live socket wins");
        drop(decoy);
        drop(w3);
        drop(w1);
    }

    #[test]
    fn wayland_discovery_absolute_ordering_is_numeric_not_lexicographic() {
        let s = Scratch::new("wl-order");
        // Lexicographically "wayland-10" < "wayland-9", numerically it's not —
        // the lowest NUMBER must win.
        let w10 = make_socket(&s.0.join("wayland-10"));
        let w9 = make_socket(&s.0.join("wayland-9"));

        assert_eq!(discover_wayland_display(&s.0).as_deref(), Some("wayland-9"));
        drop(w10);
        drop(w9);
    }
}
