//! blackwall-core: rendering engine, effect registry and output sinks for the
//! Blackwall live-wallpaper project.

/// Re-exported wgpu so downstream crates don't need their own (matching) version.
pub use wgpu;

/// Print one line to stderr that must NEVER be able to kill the process.
///
/// `eprintln!` is *not* safe for long-running daemons: when the write fails
/// (dead pipe, closed pty after the launching terminal went away, ENOSPC…),
/// std's `print_to` does `panic!("failed printing to {label}: {e}")`, and this
/// workspace builds with `panic = "abort"` — so a mere logging failure would
/// SIGABRT the whole daemon. This macro writes straight to fd 2 via
/// [`std::io::stderr`] and discards any error: worst case a log line is lost,
/// nothing else. Use it everywhere in daemon/worker code instead of `eprintln!`.
#[macro_export]
macro_rules! logln {
    ($($arg:tt)*) => {{
        use std::io::Write;
        let _ = writeln!(std::io::stderr().lock(), $($arg)*);
    }};
}

pub mod config;
pub mod effects;
pub mod engine;
#[cfg(target_os = "linux")]
pub mod images;
pub mod occlusion;
pub mod sessionenv;
pub mod sinks;

#[cfg(target_os = "linux")]
pub mod daemon;

#[cfg(test)]
mod tests {
    /// Regression for the daemon-killing print panic: when stderr cannot be
    /// written (dead pipe, closed pty, ENOSPC…), `eprintln!` panics inside std
    /// (`failed printing to stderr: …`) and with `panic = "abort"` that SIGABRTs
    /// the whole process. `logln!` must survive any stderr failure.
    ///
    /// Runs in a child whose fd 2 is /dev/full (every write returns ENOSPC —
    /// verified in-process first): there `logln!` must exit 0, where a plain
    /// `eprintln!` would panic ("failed printing to stderr") and abort.
    #[test]
    fn logln_survives_unwritable_stderr() {
        if !std::path::Path::new("/dev/full").exists() {
            return; // environment without a write-error device: skip
        }
        let mode = std::env::var("BLACKWALL_TEST_STDERR_MODE").unwrap_or_default();
        if mode == "logln" {
            crate::logln!("this line goes to /dev/full and must be dropped silently");
            std::process::exit(0);
        }

        // Premise check: this machine's /dev/full must really fail writes,
        // otherwise the child test below proves nothing. (Note: we cannot use
        // eprintln! for this — libtest captures it into an in-memory buffer.)
        {
            use std::io::Write;
            let mut full = std::fs::OpenOptions::new().write(true).open("/dev/full").unwrap();
            assert!(
                full.write_all(b"x").is_err(),
                "/dev/full did not reject a write — cannot exercise the failure path"
            );
        }

        // Child with fd 2 = /dev/full: logln! must swallow the ENOSPC and let
        // the process exit cleanly (eprintln! would panic here — that was the
        // daemon-killing bug).
        let exe = std::env::current_exe().unwrap();
        let full = std::fs::OpenOptions::new().write(true).open("/dev/full").unwrap();
        let st = std::process::Command::new(&exe)
            .env("BLACKWALL_TEST_STDERR_MODE", "logln")
            .arg("--exact")
            .arg("tests::logln_survives_unwritable_stderr")
            .stderr(std::process::Stdio::from(full))
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(st.success(), "logln! must survive an unwritable stderr (child {})", st);
    }
}