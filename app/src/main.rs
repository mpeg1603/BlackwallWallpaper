//! blackwall — live wallpaper utility.
//!   blackwall list                     — list available effects
//!   blackwall run <effect> [opts]      — live wallpaper (Wayland layer-shell)
//!   blackwall tui                      — interactive picker with live preview
//!   blackwall export <effect> [opts]   — render PNG frames offscreen (dev tool)

mod tui;

use std::path::PathBuf;

fn usage() -> ! {
    eprintln!(
        "blackwall — live wallpaper utility\n\n\
         USAGE:\n    \
         blackwall list\n    \
         blackwall run <effect> [--output NAME] [--fps N] [--keep-for a,b,c] [--no-pause]\n    \
         blackwall tui [effect]\n    \
         blackwall export <effect> [--width N] [--height N] [--times a,b,c] \
             [--out DIR] [--pattern FMT] [--params v0,...,v7]\n\n\
         EXAMPLES:\n    \
         blackwall list\n    \
         blackwall tui\n    \
         blackwall run retrowave --output HDMI-A-1 --fps 30\n    \
         blackwall export test --width 1920 --height 1080 --times 0,2.5,7 \
             --out /tmp/bw-preview"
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
        "run" => cmd_run(&mut args),
        "tui" => cmd_tui(&mut args),
        "export" => cmd_export(&mut args),
        other => {
            eprintln!("unknown command '{other}'");
            usage();
        }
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
        &blackwall_core::sinks::wayland::RunConfig { effect_id: effect_id.clone(), output, fps },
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

fn cmd_export(args: &mut dyn Iterator<Item = String>) {
    let Some(effect_id) = args.next() else { usage() };

    let mut width = 1920u32;
    let mut height = 1080u32;
    let mut times: Vec<f32> = vec![0.0, 2.5, 7.0];
    let mut out_dir = PathBuf::from("/tmp/blackwall-preview");
    let mut pattern = "{i}_t{t}.png".to_string();
    let mut param_ovr = [0f32; 8];
    let mut has_override = false;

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

    let job = blackwall_core::sinks::offscreen::ExportJob {
        effect_id: &effect_id,
        width,
        height,
        times: &times,
        out_dir,
        pattern,
        params: if has_override { &param_ovr } else { &[] },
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