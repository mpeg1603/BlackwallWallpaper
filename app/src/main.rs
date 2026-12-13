//! blackwall — live wallpaper utility (Wayland layer-shell, wgpu effects).
//!   blackwall list                      — list available effects
//!   blackwall daemon [--keep-for a,b,c] [--no-pause]
//!                                     — run the wallpaper daemon (exec-once)
//!   blackwall effect <id> [opts]        — set effect on one/all outputs via daemon
//!   blackwall img <path> [opts]         — set image wallpaper via daemon
//!   blackwall query [--json]            — show outputs + current assignments
//!   blackwall run <effect> [opts]       — standalone live wallpaper (no daemon)
//!   blackwall tui                       — interactive picker with live preview
//!   blackwall export <effect> [opts]    — render PNG frames offscreen (dev tool)

mod tui;

use std::path::PathBuf;

/// Short on-error summary (missing/unknown command). Full docs live in
/// `blackwall help`; each command also has its own page via `<cmd> --help`.
fn usage() -> ! {
    eprintln!(
        "blackwall — live wallpaper utility\n\n\
         USAGE:\n    \
         blackwall list | outputs | daemon [--keep-for a,b,c] [--no-pause] | stop\n    \
         blackwall effect <id> [--output NAME] [--params v0,v1,...] [--fps N]\n    \
         blackwall img <path|folder> [--output NAME] [--interval 30m] \
             [--scaling cover|fit|stretch|tile] [--anchor middle|top|bottom|left|right]\n    \
         blackwall query [--json]\n    \
         blackwall pause [OUTPUT] | play [OUTPUT] | toggle [OUTPUT]\n    \
         blackwall run <effect> [--output NAME] [--fps N] [--keep-for a,b,c] [--no-pause]\n    \
         blackwall tui [effect]\n    \
         blackwall export <effect|image> [--width N] [--height N] [--times a,b,c] \
             [--out DIR] [--pattern FMT] [--params v0,v1,...]\n    \
         blackwall bench [--width N] [--height N] [--frames N] [effect...]\n\n\
         Run `blackwall help` for the full manual (examples per command,\n\
         parameter grammar, scaling/anchor combinations), or `blackwall <cmd> --help`\n\
         for a single command's page."
    );
    std::process::exit(2);
}

/// Canonical per-command help pages. Rendered by `blackwall <cmd> --help` and
/// concatenated into the full manual printed by `blackwall help`. One source of
/// truth so neither surface can drift; `tests::every_command_has_a_help_section`
/// below fails the build if a dispatched command loses its section.
const HELP_SECTIONS: &[(&str, &str)] = &[
    (
        "list",
        r#"blackwall list — list available effects

Prints one row per registered effect:  <ID>  <Name>  Description.
The ID column is what `blackwall effect`, `blackwall run` and `blackwall tui` expect;
names are matched case-insensitively against IDs.

EXAMPLES:
    blackwall list                    # everything available
    blackwall list | grep -i retro    # find effects by name or description"#
    ),
    (
        "outputs",
        r#"blackwall outputs — list connected Wayland outputs

Prints one line per wl_output global:  <NAME><TAB><WIDTH>x<HEIGHT>[ ~REFRESH]  in physical pixels;
the refresh (e.g. ~99.94Hz) appears only when the compositor reports a current mode.
These names are what `--output` takes everywhere else in the CLI.

EXAMPLES:
    blackwall outputs
    # DP-3       2560x1440 ~59.94Hz
    # HDMI-A-1   1920x1080"#
    ),
    (
        "daemon",
        r#"blackwall daemon [--keep-for a,b,c] [--no-pause] — run the wallpaper daemon

Owns the actual wallpaper layers: one render worker per connected output plus a
control socket. `effect`, `img`, `query` and `stop` talk to it; assignments persist in
~/.config/blackwall/state.toml and are restored on every start, so your desktop comes
back after reboot or a compositor reload.

OCCLUSION PAUSING (per monitor): a worker idles only when an opaque fullscreen — or
geometrically full-covering borderless-maximized — window hides its output; other
outputs keep rendering. Detection uses hyprctl and fails open. Flags AND the optional
`[occlusion]` section of ~/.config/blackwall/config.toml configure it; precedence is

    CLI flag  >  config file [occlusion] keys  >  built-in defaults

FLAGS:
    --keep-for a,b,c   Window classes that do NOT count as occlusion — their fullscreen
                       windows never pause workers (default: the terminal allowlist —
                       kitty, Alacritty, foot, konsole, gnome-terminal-server, wezterm,
                       ghostty). An explicit list REPLACES that default wholesale (same
                       semantics as `run --keep-for`); an empty value (`--keep-for ""`)
                       means no allowlist: ANY covering window pauses. Overrides the
                       config file's keep_for when present.
    --no-pause         Never idle workers at all (equivalent to `[occlusion]
                        enabled = false`).

CONFIG FILE (~/.config/blackwall/config.toml):
    [occlusion]
    enabled = true          # false = same as --no-pause (default: true)
    keep_for = ["kitty"]    # replaces the built-in terminal list; [] = pause on
                            # ANY covering window. CLI --keep-for overrides this.

EXAMPLES:
    # Hyprland config — the usual way:
    exec-once = blackwall daemon

    # From a shell:
    blackwall daemon &               # background it
    blackwall daemon --keep-for mpv,firefox   # only these classes keep rendering
    blackwall stop                   # graceful shutdown via the control socket"#
    ),
    (
        "effect",
        r#"blackwall effect <id> [options] — set an effect as wallpaper

Requires a running daemon (`blackwall daemon`; usually started from exec-once).
The assignment is persisted and re-applied on daemon start.

ARGUMENTS:
    id          Effect identifier, e.g. `retrowave` (see `blackwall list`).

OPTIONS:
    --output NAME     Apply to a single output (`blackwall outputs` for names).
                      Omit to apply to every connected output.
    --params v0,...   Up to 16 comma-separated numbers tuning the effect shader.
                      Values map in order onto uniform slots p0.x..p3.w (max 16);
                      each effect ignores the slots it does not use, and unused
                      slots keep their defaults. Accepts negatives and decimals.
                      Per-effect meaning/ranges: the labeled sliders on the params
                      panel of `blackwall tui` (Tab from the effect list).
    --fps N           Cap this assignment's refresh at N frames per second."#
    ),
    (
        "img",
        r#"blackwall img <path|folder> [options] — set an image or slideshow wallpaper

Requires a running daemon. Routing by what `path` is:
    .png/.jpg/...  still image, scaled per --scaling/--anchor
    .gif/.webp     animated; loops forever, same fitment options as stills
    folder         slideshow rotating through its images (--interval governs dwell)

ARGUMENTS:
    path          File or directory. `~` is expanded by your shell, not blackwall —
                  pass an absolute or already-expanded relative path.

OPTIONS:
    --output NAME     Apply to one output; omit for all outputs.
    --interval SPEC   Slideshow dwell per image (folders only). Grammar: plain
                      seconds (`900`) or suffixed `45s` / `20m` / `1h`. Default 30m.
    --scaling MODE    How the picture fills the output:
                        cover     scale up, crop overflow to fill — DEFAULT
                        fit       letterbox so the whole image is visible
                        stretch   ignore aspect ratio, fill exactly
                        tile      repeat at native pixel size (no scaling)
                      Folders always use cover; GIF/WebP honor this too.
    --anchor A        Focus point for `cover` and `fit`:
                        middle    default — centered crop / bars split evenly
                        top|bottom   keep that edge, crop/bar the opposite side
                        left|right   same, horizontally
                      Ignored by `stretch` and `tile`.

COMBOS:
    --scaling cover  + --anchor X : anchor picks which part of the image survives
                                    the crop; the rest is cut off.
    --scaling fit    + --anchor X : whole image visible, pushed against edge X,
                                    letterbox bars on the other side(s).
    --scaling stretch/tile        : both flags ignored.

EXAMPLES:
    blackwall img ~/Pictures/Wallpapers/retrowave.jpg --output HDMI-A-1
    blackwall img ~/Pictures/Wallpapers/trip --interval 20m   # slideshow, all outputs
    blackwall img wall.png --scaling fit                      # letterbox the whole shot
    blackwall img wall.png --scaling cover --anchor top       # crop keeps the sky
    blackwall anim.gif                                        # animated wallpaper"#
    ),
    (
        "query",
        r#"blackwall query [--json] — show outputs and current assignments

One line per output (`<NAME><TAB><description>`) in human mode; descriptions are
`effect:<id>`, `image:<path>` or `slideshow:<dir> every Nm`. `--json` emits a single
JSON object with an "assignments" map (kind, id/path, params, scaling, anchor), the live
worker list and a per-output "paused" map (manual pause state) — handy for scripts.

EXAMPLES:
    blackwall query
    # HDMI-A-1   image:/home/you/Pictures/wall.jpg
    blackwall query --json | jq '.assignments."DP-3".id'"#
    ),
    (
        "stop",
        r#"blackwall stop — shut the running daemon down

Sends a graceful shutdown over the control socket and waits for confirmation.
Current assignments are already persisted in ~/.config/blackwall/state.toml, so the
next `blackwall daemon` start restores them exactly. Fails with exit 1 when no daemon
is listening."#
    ),
    (
        "pause",
        r#"blackwall pause [OUTPUT] — freeze wallpaper effects on their current frame

Stops the targeted outputs' workers from rendering or presenting entirely, so GPU
usage drops to ~0%. The compositor keeps displaying the last-committed buffer: the
animation simply freezes on screen. Nothing is captured or saved to disk. State is
ephemeral — restarting `blackwall daemon` plays again — and any content change
(`effect`, `img`) auto-resumes that output.

Composes with occlusion pausing: resuming an output that a fullscreen window still
covers keeps it frozen until uncovered (the manual flag clears, the detector's verdict
stands).

ARGUMENTS:
    OUTPUT        Freeze one output (`blackwall outputs` for names); omit to freeze
                  every connected output. Prints one status line per target."#
    ),
    (
        "play",
        r#"blackwall play [OUTPUT] — resume frozen wallpaper effects

Clears the manual pause on the targeted outputs; animation continues from where it
froze, with frame pacing resynced to "now" (no burst-catch-up). Same targeting and
output lines as `blackwall pause` (`playing DP-3`, ...); occlusion still applies — an
output hidden behind a fullscreen window stays frozen until uncovered."#
    ),
    (
        "toggle",
        r#"blackwall toggle [OUTPUT] — flip the paused/playing state per output

Frozen outputs start playing, playing outputs freeze; each targeted output flips
independently of the others' states. Without OUTPUT it acts on all outputs, so a mixed
group (`pause DP-3`, then `toggle`) comes back fully animated. Prints one line per
target: `paused NAME` or `playing NAME`. Same ephemeral semantics as pause/play."#
    ),
    (
        "run",
        r#"blackwall run <effect> [options] — standalone live wallpaper (no daemon)

Renders one effect directly on a layer-shell surface without the daemon — useful for
trying effects ad hoc or running blackwall without exec-once. Nothing is persisted.

OPTIONS:
    --output NAME     Render on a single output; omit for all outputs.
    --fps N           Frame cap (0 = sink default / vsync).
    --keep-for a,b,c  Window classes that do NOT count as occlusion — the effect
                      keeps rendering while a fullscreen client of one of these
                      classes covers the screen (default: any fullscreen client
                      pauses workers, per the daemon's occlusion policy).
    --no-pause        Disable pausing entirely."#
    ),
    (
        "tui",
        r#"blackwall tui [effect] — interactive picker with live preview

Full-screen terminal UI with four sections: Effects, Images, Settings, Outputs.
Optional initial effect id (default: aurora). Applies selections through the
daemon, so start `blackwall daemon` first if you want changes to stick.

SECTIONS:
    Effects   Pick an effect and tune its parameters live.
    Images    Wallpaper sources: folders you add once are remembered and scanned
              recursively (png/jpg/jpeg/gif/webp/bmp). Each folder row applies a
              slideshow; image rows apply that single wallpaper. Empty until you
              add your first source with `-`.
    Settings  Read-only overview: version, daemon status, config paths, source
              counts, target output, FPS cap.
    Outputs   Connected monitors and what each currently shows.

KEYS:
    Tab / Shift+Tab   Cycle focus: effect list -> param sliders -> images ->
                      settings -> outputs (wraps around)
    1 .. 4            Jump straight to a section (Effects/Images/Settings/Outputs)
    Up/Down or k/j    Navigate within the focused panel
    Enter             Apply to the selected output: an effect, one image as
                      wallpaper, or a source folder as a slideshow (30m dwell)
    Left/Right or h/l Adjust the highlighted parameter while on the sliders panel
    s / a / t         Images: cycle scaling mode / anchor edge / slideshow interval of
                      the selected source row
    -                 Images: add a wallpaper source folder (~ expands; Del
                      removes the selected source from the list only — files on
                      disk are never touched)
    i                 Images: apply an arbitrary path directly, with optional fit
                      spec `<path> scaling[:anchor]` (e.g. ~/Pictures/w.png fit:top)
    o                 Cycle which output receives the next apply
    f                 Cycle the FPS cap used for applies
    r                 Refresh daemon status / current assignments
    q or Esc, Ctrl-C  Quit"#
    ),
    (
        "export",
        r#"blackwall export <effect|image> [options] — render frames to PNG files

Headless dev/QA tool; needs a GPU but no compositor. If the argument is an existing
file on disk it renders through the production image-blit pipeline (--scaling and
--anchor apply); otherwise it must be an effect ID and renders that effect's shader.

ARGUMENTS:
    target        Effect id, or path to an image file.

OPTIONS:
    --width N / --height N   Frame size in pixels (default 1920x1080).
    --times t1,t2,...        Animation times in seconds to render; each becomes one
                             PNG (default `0,2.5,7` — three frames across the loop).
                             Stills ignore this beyond frame zero.
    --out DIR                Output directory (default /tmp/blackwall-preview),
                             created if missing.
    --pattern FMT            Filename template: {i} = render index, {t} = time in
                             seconds (default `{i}_t{t}.png`).
    --params v0,...          Same 16-slot parameter list as `blackwall effect`.
    --scaling MODE           Image-pipeline fitment only (cover/fit/stretch/tile).
    --anchor A               Image-pipeline focus point (middle/top/bottom/left/right)."#
    ),
    (
        "bench",
        r#"blackwall bench [effects...] [--width N] [--height N] [--frames N]

Synchronized GPU timing: renders the given effects offscreen and reports average
ms/frame plus an approximate FPS cap per effect, ending with the worst-case row.
With no effect names given, benchmarks every registered effect (IDs match
case-insensitively). Needs a GPU; does not touch your desktop.

OPTIONS:
    --width N / --height N   Benchmark resolution (default 1920x1080).
    --frames N               Frames per effect (default 60, minimum 1).

EXAMPLES:
    blackwall bench                        # everything at 1080p
    blackwall bench retrowave embers       # just these two
    blackwall bench --width 3840 --height 2160   # 4K cost check"#
    ),
];

/// Write a help page to stdout; a closed pipe (`blackwall help | head`) exits 0
/// quietly instead of panicking in the println! macro.
fn emit_page(text: &str) {
    use std::io::Write;
    let stdout = std::io::stdout();
    let mut h = stdout.lock();
    if writeln!(h, "{text}").is_err() {
        std::process::exit(0);
    }
}

fn print_full_help() {
    let mut text = format!(
        "blackwall — live wallpaper utility for Wayland (wgpu effects, images, slideshows)\n\n\
         USAGE:\n    \
         blackwall <command> [options]\n    \
         blackwall help              this manual   (also: --help, -h)\n    \
         blackwall <cmd> --help      one command's page\n\n\
         DAEMON MODEL:\n    \
         `effect`, `img` and `query` talk to a background daemon that owns the wallpaper\n\
         layers; start it once from your compositor config (Hyprland: `exec-once = blackwall\n\
         daemon`). Assignments persist in ~/.config/blackwall/state.toml and are restored on\n\
         every start. `list`, `outputs`, `run`, `export` and `bench` work without any daemon.\n"
    );
    for (_, page) in HELP_SECTIONS {
        text.push_str(page);
        text.push_str("\n\n");
    }
    emit_page(text.trim_end());
}

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();

    // Help routing: full manual, per-command pages. Everything below keeps the
    // original exit codes (unknown command / bad usage stays exit 2 via usage()).
    match argv.first().map(String::as_str) {
        Some("help") | Some("--help") | Some("-h") => {
            print_full_help();
            return;
        }
        _ => {}
    }
    if argv.len() >= 2 && (argv[1] == "--help" || argv[1] == "-h") {
        match HELP_SECTIONS.iter().find(|(c, _)| *c == argv[0]) {
            Some((_, page)) => emit_page(page),
            None => usage(),
        }
        return;
    }

    let mut args = argv.into_iter();
    let Some(cmd) = args.next() else { usage() };

    match cmd.as_str() {
        "list" => cmd_list(),
        "outputs" => {
            match blackwall_core::sinks::wayland::list_outputs_detailed() {
                Ok(v) if v.is_empty() => println!("(no wl_output globals found)"),
                Ok(v) => for o in &v {
                    let hz = o.refresh_mhz.map(|m| format!(" ~{}Hz", blackwall_core::sinks::wayland::format_refresh_hz(m))).unwrap_or_default();
                    println!("{}\t{}x{}{hz}", o.name, o.width, o.height);
                },
                Err(e) => { eprintln!("failed: {e}"); std::process::exit(1); }
            }
        }
        "daemon" => cmd_daemon(&mut args),
        "effect" => cmd_set(&mut args, "effect"),
        "img" => cmd_set(&mut args, "image"),
        "query" => cmd_query(&mut args),
        "pause" => cmd_pause_toggle("pause", &mut args),
        "play" => cmd_pause_toggle("play", &mut args),
        "toggle" => cmd_pause_toggle("toggle", &mut args),

        "stop" => {
            match blackwall_core::daemon::request(&serde_json::json!({"cmd": "stop"})) {
                Ok(r) if r.get("ok").and_then(serde_json::Value::as_bool) == Some(true) => println!("stopped"),
                Ok(r) => { eprintln!("{}", r.get("error").and_then(serde_json::Value::as_str).unwrap_or("failed")); std::process::exit(1); }
                Err(e) => { eprintln!("{e}"); std::process::exit(1); }
            }
        }
        "run" => cmd_run(&mut args),
        "tui" => cmd_tui(&mut args),
        "export" => cmd_export(&mut args),
        "bench" => cmd_bench(&mut args),
        other => {
            eprintln!("unknown command '{other}'");
            usage();
        }
    }
}

/// `blackwall daemon` — wallpaper daemon: one worker per output + control socket.
fn cmd_daemon(args: &mut dyn Iterator<Item = String>) {
    let mut no_pause = false;
    // None = flag absent → config.toml `[occlusion] keep_for`, else built-in default.
    // Some(list) (even empty) replaces lower layers wholesale; empty = no allowlist.
    let mut keep_for: Option<Vec<String>> = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--no-pause" => no_pause = true,
            "--keep-for" => {
                if let Some(spec) = args.next() {
                    // Trim and drop empty entries so `--keep-for ""` yields a truly
                    // empty list ("pause on ANY covering window"), matching the
                    // config's `keep_for = []` semantics.
                    keep_for = Some(
                        spec.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()).map(String::from).collect(),
                    );
                } else {
                    usage();
                }
            }
            other => { eprintln!("unknown option '{other}'"); usage(); }
        }
    }

    #[cfg(target_os = "linux")]
    {
        if let Err(e) = blackwall_core::daemon::run(blackwall_core::daemon::DaemonOptions { no_pause, keep_for }) {
            // Lock-busy is the expected coexistence outcome (another owner already
            // serves): core logged the hint; exit with the dedicated code the systemd
            // unit declares clean — NOT "failed".
            if blackwall_core::daemon::is_lock_busy(&e) {
                std::process::exit(blackwall_core::daemon::EXIT_CODE_LOCK_BUSY);
            }
            eprintln!("daemon failed: {e}");
            std::process::exit(1);
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (no_pause, keep_for);
        eprintln!("daemon requires Linux/Wayland");
        std::process::exit(1);
    }
}

/// `blackwall effect <id>` / `blackwall img <path|folder>` — set a wallpaper via the daemon.
fn cmd_set(args: &mut dyn Iterator<Item = String>, kind: &str) {
    let Some(value) = args.next() else { usage() };

    let mut output = None;
    let mut params: Option<Vec<f32>> = None;
    let mut fps: Option<u32> = None;
    let mut interval_secs: u64 = blackwall_core::config::Assignment::DEFAULT_SLIDESHOW_SECS;
    let mut scaling: Option<String> = None;
    let mut anchor: Option<String> = None;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--output" => output = Some(args.next().unwrap_or_else(|| usage())),
            "--params" => {
                if let Some(spec) = args.next() {
                    params = Some(
                        spec.split(',').filter_map(|s| s.trim().parse::<f32>().ok()).collect(),
                    );
                } else {
                    usage();
                }
            }
            "--fps" => fps = args.next().and_then(|v| v.parse().ok()),
            "--interval" => interval_secs = parse_interval(&args.next().unwrap_or_else(|| usage())),
            "--scaling" => scaling = Some(validate_fit("--scaling", &args.next().unwrap_or_else(|| usage()),
                &blackwall_core::images::Scaling::NAMES)),
            "--anchor" => anchor = Some(validate_fit("--anchor", &args.next().unwrap_or_else(|| usage()),
                &blackwall_core::images::Anchor::NAMES)),
            other => { eprintln!("unknown option '{other}'"); usage(); }
        }
    }

    let assignment = match kind {
        "effect" => {
            serde_json::json!({ "kind": "effect", "id": value, "params": params })
        }
        _ => {
            if params.is_some() || fps.is_some() {
                eprintln!("--params/--fps apply to effects only");
                std::process::exit(2);
            }
            if (scaling.is_some() || anchor.is_some()) && blackwall_core::config::expand_tilde(&value).is_dir() {
                eprintln!("--scaling/--anchor apply to single-image wallpapers, not folders");
                std::process::exit(2);
            }
            let p = blackwall_core::config::expand_tilde(&value);
            if p.is_dir() {
                // Folder => slideshow assignment; the daemon owns rotation.
                serde_json::json!({
                    "kind": "folder",
                    "dir": p.display().to_string(),
                    "interval_secs": interval_secs,
                })
            } else if p.is_file() {
                serde_json::json!({
                    "kind": "image",
                    "path": p.display().to_string(),
                    "scaling": scaling,
                    "anchor": anchor,
                })
            } else {
                eprintln!("not found: {}", p.display());
                std::process::exit(1);
            }
        }
    };

    let mut req = serde_json::json!({ "cmd": "set", "target": output.as_deref().unwrap_or("all"), "assignment": assignment });
    if let Some(f) = fps {
        req["fps"] = serde_json::json!(f);
    }

    match blackwall_core::daemon::request(&req) {
        Ok(r) if r.get("ok").and_then(serde_json::Value::as_bool) == Some(true) => {
            let applied = r.get("applied").and_then(serde_json::Value::as_array).cloned().unwrap_or_default();
            let names: Vec<String> = applied.iter().filter_map(|v| v.as_str().map(String::from)).collect();
            println!("applied to {}", names.join(", "));
        }
        Ok(r) => {
            eprintln!("{}", r.get("error").and_then(serde_json::Value::as_str).unwrap_or("unknown daemon error"));
            std::process::exit(1);
        }
        Err(e) => { eprintln!("{e}"); std::process::exit(1); }
    }
}

/// Validate a --scaling/--anchor value against the known names (fail fast, friendly).
fn validate_fit(flag: &str, val: &str, allowed: &[&'static str]) -> String {
    let v = val.trim().to_ascii_lowercase();
    if allowed.contains(&v.as_str()) {
        v
    } else {
        eprintln!("invalid {flag} '{val}' (expected one of: {})", allowed.join(", "));
        std::process::exit(2);
    }
}

/// Parse an interval spec: plain seconds, or with s/m/h suffix ("45s", "30m", "2h").
fn parse_interval(s: &str) -> u64 {
    let t = s.trim();
    let (num, mult): (&str, u64) = match t.chars().last() {
        Some('s') | Some('S') => (&t[..t.len() - 1], 1),
        Some('m') | Some('M') => (&t[..t.len() - 1], 60),
        Some('h') | Some('H') => (&t[..t.len() - 1], 3600),
        _ => (t, 1),
    };
    match num.trim().parse::<u64>() {
        Ok(v) if v > 0 => v * mult,
        _ => { eprintln!("bad interval '{s}' (use e.g. 900, 45s, 30m, 2h)"); std::process::exit(2); }
    }
}

/// `blackwall query [--json]` — outputs and current assignments from the daemon.
fn cmd_query(args: &mut dyn Iterator<Item = String>) {
    let mut as_json = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--json" => as_json = true,
            other => { eprintln!("unknown option '{other}'"); usage(); }
        }
    }

    match blackwall_core::daemon::request(&serde_json::json!({"cmd": "query"})) {
        Ok(r) if r.get("ok").and_then(serde_json::Value::as_bool) == Some(true) => {
            if as_json {
                println!("{r}");
                return;
            }
            let workers = r.get("workers").and_then(serde_json::Value::as_array).cloned().unwrap_or_default();
            for wname in &workers {
                let name = wname.as_str().unwrap_or("?");
                let a = r.pointer(&format!("/assignments/{name}"));
                let desc = match a.and_then(|v| v.get("kind").and_then(serde_json::Value::as_str)) {
                    Some("effect") => {
                        let id = a.and_then(|v| v.get("id")).and_then(serde_json::Value::as_str).unwrap_or("?");
                        format!("effect:{id}")
                    }
                    Some("image") => {
                        let p = a.and_then(|v| v.get("path")).and_then(serde_json::Value::as_str).unwrap_or("?");
                        format!("image:{p}")
                    }
                    Some("folder") => {
                        let d = a.and_then(|v| v.get("dir")).and_then(serde_json::Value::as_str).unwrap_or("?");
                        let secs = a.and_then(|v| v.get("interval_secs")).and_then(serde_json::Value::as_u64).unwrap_or(1800);
                        format!("slideshow:{d} every {}m", (secs + 29) / 60)
                    }
                    _ => "(none)".into(),
                };
                println!("{name}\t{desc}");
            }
        }
        Ok(r) => { eprintln!("{}", r.get("error").and_then(serde_json::Value::as_str).unwrap_or("unknown daemon error")); std::process::exit(1); }
        Err(e) => { eprintln!("{e}"); std::process::exit(1); }
    }
}

/// `blackwall pause|play|toggle [OUTPUT]` — freeze/resume wallpaper effects via the daemon.
fn cmd_pause_toggle(cmd_name: &str, args: &mut dyn Iterator<Item = String>) {
    // Optional single positional arg = output name; anything else is a usage error.
    let target = args.next();
    if let Some(extra) = args.next() {
        eprintln!("unknown option '{extra}'");
        usage();
    }

    let mut req = serde_json::json!({ "cmd": cmd_name });
    if let Some(t) = target {
        req["target"] = serde_json::json!(t);
    }

    match blackwall_core::daemon::request(&req) {
        Ok(r) if r.get("ok").and_then(serde_json::Value::as_bool) == Some(true) => {
            // Uniform daemon response: one boolean per targeted output, so mixed
            // states print accurately (`paused DP-3` / `playing HDMI-A-1`).
            let paused = r.get("paused").and_then(serde_json::Value::as_object);
            for (name, state) in paused.into_iter().flatten() {
                println!("{} {}", if state.as_bool() == Some(true) { "paused" } else { "playing" }, name);
            }
        }
        Ok(r) => { eprintln!("{}", r.get("error").and_then(serde_json::Value::as_str).unwrap_or("unknown daemon error")); std::process::exit(1); }
        Err(e) => { eprintln!("{e}"); std::process::exit(1); }
    }
}

fn cmd_list() {
    println!("{:<14} {:<20} DESCRIPTION", "ID", "NAME");
    for e in blackwall_core::effects::all() {
        println!("{:<14} {:<20} {}", e.id, e.name, e.description);
    }
}

/// `blackwall run <effect>` — live wallpaper on a Wayland layer-shell surface.
fn cmd_run(args: &mut dyn Iterator<Item = String>) {
    let Some(effect_id) = args.next() else { usage() };

    let mut policy = blackwall_core::occlusion::OcclusionPolicy::default();
    let mut no_pause = false;
    let mut output = None;
    let mut fps = 0u32;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--keep-for" => {
                if let Some(spec) = args.next() {
                    policy.keep_for = spec.split(',').map(|s| s.trim().to_string()).collect();
                } else {
                    usage();
                }
            }
            "--no-pause" => no_pause = true,
            "--output" => output = Some(args.next().unwrap_or_else(|| usage())),
            "--fps" => fps = args.next().and_then(|v| v.parse().ok()).unwrap_or_else(|| usage()),
            other => {
                eprintln!("unknown option '{other}'");
                usage();
            }
        }
    }

    if blackwall_core::effects::get(&effect_id).is_none() {
        eprintln!("unknown effect '{effect_id}' — try `blackwall list`");
        std::process::exit(1);
    }

    let ctx = match blackwall_core::engine::GpuContext::new() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("GPU init failed: {e}");
            std::process::exit(1);
        }
    };

    let mut uniforms = blackwall_core::engine::Uniforms::default();

    let detector: Box<dyn blackwall_core::occlusion::OcclusionDetector> = if no_pause {
        Box::new(blackwall_core::occlusion::NoopDetector)
    } else {
        blackwall_core::occlusion::detect(policy)
    };

    // No controller attached on the plain CLI path; keep the sender alive so
    // the worker's channel stays open (a dropped sender would stop the run).
    let (ctrl_tx, ctrl_rx) = std::sync::mpsc::channel();
    std::mem::forget(ctrl_tx);

    #[cfg(target_os = "linux")]
    let result = blackwall_core::sinks::wayland::run(
        &ctx,
        &blackwall_core::sinks::wayland::RunConfig {
            content: blackwall_core::sinks::wayland::StartContent::Effect(effect_id.clone()),
            output,
            fps,
            params: vec![],
        },
        &mut uniforms,
        detector,
        ctrl_rx,
    );
    #[cfg(not(target_os = "linux"))]
    let result: Result<(), _> = Err(blackwall_core::engine::EngineError(
        "live sink not implemented on this platform".into(),
    ));

    if let Err(e) = result {
        eprintln!("run failed: {e}");
        std::process::exit(1);
    }
}

/// `blackwall tui [effect]` — interactive switcher with live preview.
fn cmd_tui(args: &mut dyn Iterator<Item = String>) {
    let initial = args.next().unwrap_or_else(|| "aurora".to_string());
    if let Err(e) = tui::run(&initial) {
        eprintln!("tui failed: {e}");
        std::process::exit(1);
    }
}

/// `blackwall bench [--width N] [--height N] [--frames N] [effect...]` —
/// synchronized per-frame GPU timing for every (or the listed) effects.
fn cmd_bench(args: &mut dyn Iterator<Item = String>) {
    let mut width = 1920u32;
    let mut height = 1080u32;
    let mut frames = 60u32;
    let mut only: Vec<String> = Vec::new();

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--width" => width = arg_next(args),
            "--height" => height = arg_next(args),
            "--frames" => frames = arg_next(args),
            other => only.push(other.to_string()),
        }
    }

    let ctx = match blackwall_core::engine::GpuContext::new() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("GPU init failed: {e}");
            std::process::exit(1);
        }
    };

    let ubo = blackwall_core::engine::SharedUniformBuffer::new(&ctx);
    let format = blackwall_core::engine::OFFSCREEN_FORMAT;

    println!(
        "blackwall bench — {}x{}, {} frames/effect (GPU-synced, avg ms/frame)",
        width, height, frames
    );
    println!("{:<14} {:>10} {:>10}", "EFFECT", "MS/FRAME", "~FPS CAP");

    let mut worst = 0f64;
    for effect in blackwall_core::effects::all() {
        if !only.is_empty() && !only.iter().any(|o| o.eq_ignore_ascii_case(effect.id)) {
            continue;
        }
        let mut uniforms = blackwall_core::engine::Uniforms::default();
        blackwall_core::effects::seed_params(effect, &mut uniforms);

        let (pipeline, layout, res) = match blackwall_core::engine::build_effect_pipeline(&ctx, effect, format) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("{:<14} FAILED: {e}", effect.id);
                continue;
            }
        };
        let bind_group = blackwall_core::engine::create_effect_bind_group(
            &ctx, &ubo, "bench-bg", &layout, res.as_ref(),
        );
        let _bench_res = res; // kept alive for the whole benchmark; dropped after bind_group (reverse decl order)

        let ms = blackwall_core::engine::bench_pipeline(
            &ctx, &ubo, &pipeline, &bind_group, width, height, frames.max(1), &mut uniforms,
        );
        worst = worst.max(ms);
        println!(
            "{:<14} {:>10.3} {:>10}",
            effect.id,
            ms,
            if ms > 0.0 { format!("{}", (1000.0 / ms) as u32) } else { "∞".into() }
        );
    }
    println!("\nworst case: {worst:.3} ms/frame ({:.0} fps headroom floor)", if worst > 0.0 { 1000.0 / worst } else { 9999.0 });
}

fn arg_next(args: &mut dyn Iterator<Item = String>) -> u32 {
    args.next().and_then(|v| v.parse().ok()).unwrap_or_else(|| usage())
}

fn cmd_export(args: &mut dyn Iterator<Item = String>) {
    let Some(effect_id) = args.next() else { usage() };

    let mut width = 1920u32;
    let mut height = 1080u32;
    let mut times: Vec<f32> = vec![0.0, 2.5, 7.0];
    let mut out_dir = PathBuf::from("/tmp/blackwall-preview");
    let mut pattern = "{i}_t{t}.png".to_string();
    let mut param_ovr = [0f32; 16];
    let mut has_override = false;
    let mut scaling = blackwall_core::images::Scaling::Cover;
    let mut anchor = blackwall_core::images::Anchor::Middle;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--width" => width = args.next().and_then(|v| v.parse().ok()).unwrap_or_else(|| usage()),
            "--height" => height = args.next().and_then(|v| v.parse().ok()).unwrap_or_else(|| usage()),
            "--times" => {
                if let Some(spec) = args.next() {
                    times = spec
                        .split(',')
                        .filter_map(|s| s.trim().parse::<f32>().ok())
                        .collect();
                    if times.is_empty() {
                        usage();
                    }
                } else {
                    usage();
                }
            }
            "--out" => out_dir = args.next().map(PathBuf::from).unwrap_or_else(|| usage()),
            "--pattern" => pattern = args.next().unwrap_or_else(|| usage()),
            // Image-mode fit options (ignored when exporting an effect).
            "--scaling" => scaling = blackwall_core::images::Scaling::from_name(
                &validate_fit("--scaling", &args.next().unwrap_or_else(|| usage()),
                    &blackwall_core::images::Scaling::NAMES)),
            "--anchor" => anchor = blackwall_core::images::Anchor::from_name(
                &validate_fit("--anchor", &args.next().unwrap_or_else(|| usage()),
                    &blackwall_core::images::Anchor::NAMES)),
            // Per-effect param overrides: "--params 0.8,1.2,..." maps to params[0..].
            "--params" => {
                if let Some(spec) = args.next() {
                    for (k, v) in spec.split(',').enumerate().take(16) {
                        param_ovr[k] = v.trim().parse().unwrap_or(param_ovr[k]);
                        has_override = true;
                    }
                } else {
                    usage();
                }
            }
            other => {
                eprintln!("unknown option '{other}'");
                usage();
            }
        }
    }

    // A path that exists on disk renders through the image-blit pipeline;
    // anything else is treated as an effect id.
    let target = {
        let p = PathBuf::from(&effect_id);
        if p.exists() && p.is_file() {
            blackwall_core::sinks::offscreen::ExportTarget::Image(p)
        } else {
            blackwall_core::sinks::offscreen::ExportTarget::Effect(&effect_id)
        }
    };
    let job = blackwall_core::sinks::offscreen::ExportJob {
        target,
        width,
        height,
        times: &times,
        out_dir,
        pattern,
        params: if has_override { &param_ovr } else { &[] },
        scaling,
        anchor,
    };

    match blackwall_core::sinks::offscreen::run(&job) {
        Ok(paths) => {
            for p in paths {
                println!("{}", p.display());
            }
        }
        Err(e) => {
            eprintln!("export failed: {e}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::HELP_SECTIONS;

    /// Every command dispatched by main() must have a help section — catches the
    /// classic rot where a new command ships without docs (and `<cmd> --help`
    /// silently falls into usage()). Keep in sync with the match in main().
    const DISPATCHED_COMMANDS: &[&str] = &[
        "list", "outputs", "daemon", "effect", "img", "query", "stop", "pause", "play", "toggle", "run", "tui", "export", "bench",
    ];

    #[test]
    fn every_command_has_a_help_section() {
        for cmd in DISPATCHED_COMMANDS {
            let (name, page) = HELP_SECTIONS
                .iter()
                .find(|(c, _)| c == cmd)
                .unwrap_or_else(|| panic!("no help section for dispatched command '{cmd}'"));
            assert!(!page.trim().is_empty(), "empty help section for '{cmd}'");
            // Section pages open with "blackwall <command>" so copy-paste drift is visible.
            assert!(
                page.starts_with(&format!("blackwall {name}")),
                "help section for '{cmd}' does not start with its name: {}",
                &page[..page.len().min(60)]
            );
        }
    }

    #[test]
    fn help_section_names_are_unique() {
        let mut seen: Vec<&str> = Vec::new();
        for (name, _) in HELP_SECTIONS {
            assert!(!seen.contains(name), "duplicate help section '{name}'");
            seen.push(name);
        }
    }
}
