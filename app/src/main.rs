//! blackwall — live wallpaper utility (Wayland layer-shell, wgpu effects).
//!   blackwall list                      — list available effects
//!   blackwall daemon [--no-pause]       — run the wallpaper daemon (exec-once)
//!   blackwall effect <id> [opts]        — set effect on one/all outputs via daemon
//!   blackwall img <path> [opts]         — set image wallpaper via daemon
//!   blackwall query [--json]            — show outputs + current assignments
//!   blackwall run <effect> [opts]       — standalone live wallpaper (no daemon)
//!   blackwall tui                       — interactive picker with live preview
//!   blackwall export <effect> [opts]    — render PNG frames offscreen (dev tool)

mod tui;

use std::path::PathBuf;

fn usage() -> ! {
    eprintln!(
        "blackwall — live wallpaper utility\n\n\
         USAGE:\n    \
         blackwall list\n    \
         blackwall daemon [--no-pause]\n    \
         blackwall effect <id> [--output NAME] [--params v0,...,v7] [--fps N]\n    \
         blackwall img <path|folder> [--output NAME] [--interval 30m]\n    \
         blackwall query [--json]\n    \
         blackwall run <effect> [--output NAME] [--fps N] [--keep-for a,b,c] [--no-pause]\n    \
         blackwall tui [effect]\n    \
         blackwall export <effect> [--width N] [--height N] [--times a,b,c] \
             [--out DIR] [--pattern FMT] [--params v0,...,v7]\n    \
         blackwall bench [--width N] [--height N] [--frames N] [effect...]\n\n\
         NOTE: effect/img/query talk to the daemon — start it first:\n    \
         blackwall daemon &   (Hyprland: exec-once = blackwall daemon)\n\n\
         EXAMPLES:\n    \
         blackwall daemon\n    \
         blackwall effect retrowave --output DP-3\n    \
         blackwall img ~/Pictures/Wallpapers/trip --interval 20m\n    \
         blackwall query"
    );
    std::process::exit(2);
}

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(cmd) = args.next() else { usage() };

    match cmd.as_str() {
        "list" => cmd_list(),
        "outputs" => {
            match blackwall_core::sinks::wayland::list_outputs() {
                Ok(v) if v.is_empty() => println!("(no wl_output globals found)"),
                Ok(v) => for (name, w, h) in &v { println!("{name}\t{w}x{h}") },
                Err(e) => { eprintln!("failed: {e}"); std::process::exit(1); }
            }
        }
        "daemon" => cmd_daemon(&mut args),
        "effect" => cmd_set(&mut args, "effect"),
        "img" => cmd_set(&mut args, "image"),
        "query" => cmd_query(&mut args),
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
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--no-pause" => no_pause = true,
            other => { eprintln!("unknown option '{other}'"); usage(); }
        }
    }

    #[cfg(target_os = "linux")]
    {
        if let Err(e) = blackwall_core::daemon::run(blackwall_core::daemon::DaemonOptions { no_pause }) {
            eprintln!("daemon failed: {e}");
            std::process::exit(1);
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = no_pause;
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

        let (pipeline, layout) = match blackwall_core::engine::build_pipeline(&ctx, effect.id, effect.wgsl, format) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("{:<14} FAILED: {e}", effect.id);
                continue;
            }
        };
        let bind_group = ubo.create_bind_group(&ctx, "bench-bg", &layout);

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
    let mut param_ovr = [0f32; 8];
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
                    for (k, v) in spec.split(',').enumerate().take(8) {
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