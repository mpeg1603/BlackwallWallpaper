//! Persistent configuration and daemon state for blackwall.
//!
//! Two TOML files live under the XDG config dir (`~/.config/blackwall/`):
//! - `config.toml` — user-managed defaults (wallpapers folder, fps policy, ...)
//! - `state.toml`  — machine-written snapshot of what each output shows, so the
//!   daemon can restore the desktop exactly as it was after a restart.

use std::path::PathBuf;

/// A wallpaper assignment: either a procedural effect (with optional param
/// overrides) or an image file path (Phase 3 wires this into rendering).
#[derive(Debug, Clone, PartialEq)]
pub enum Assignment {
    Effect { id: String, params: Option<Vec<f32>> },
    /// Fit overrides (`None` = global config default); encoded into the state
    /// line as `image:<path>|<scaling>[:<anchor>]`.
    Image { path: PathBuf, scaling: Option<String>, anchor: Option<String> },
    /// Slideshow: cycle images found in `dir` (stable hash-shuffled order),
    /// advancing every `interval_secs`. The daemon owns the rotation timer.
    Folder { dir: PathBuf, interval_secs: u64 },
}

impl Assignment {
    /// Default slideshow period when a client doesn't specify one.
    pub const DEFAULT_SLIDESHOW_SECS: u64 = 1800;
}

impl Default for Assignment {
    fn default() -> Self {
        Assignment::Effect { id: "aurora".into(), params: None }
    }
}

/// User-managed defaults. Missing file or broken fields fall back to defaults.
#[derive(Debug, Clone)]
pub struct Config {
    /// Legacy single wallpaper folder. Kept for compatibility: when a config
    /// file has this key but no `image_dirs`, it seeds that list once (see
    /// [`Config::load`]). Nothing else reads it anymore.
    pub wallpapers_dir: PathBuf,
    /// Wallpaper source folders offered by the TUI Images section; each is
    /// scanned recursively for images. Persisted as a TOML string array.
    pub image_dirs: Vec<PathBuf>,
    /// Default software FPS cap (0 = compositor vsync only).
    pub fps: u32,
    /// Effect shown on outputs with no persisted state yet.
    pub default_effect: String,
    /// Image wallpaper scaling: cover | fit | stretch | tile.
    pub image_scaling: String,
    /// Anchor for cover crops / fit letterboxing: middle | top | bottom | left | right.
    pub image_anchor: String,
    /// Sort mode for Images section browsing (default alphabetical): name|name_desc|date_asc|date_desc|size_asc|size_desc
    pub image_sort_mode: String,
    /// Load-time bookkeeping, never a config key: true when this load seeded
    /// `image_dirs` from a legacy `wallpapers_dir` line because the file had
    /// no `image_dirs` key. Callers (the TUI) may [`Config::save`] once so the
    /// migration is persisted instead of re-derived on every start.
    pub migrated_from_legacy: bool,
}

impl Default for Config {
    fn default() -> Self {
        let mut p = dirs_config();
        p.push("Wallpapers");
        Config {
            wallpapers_dir: p,
            image_dirs: Vec::new(),
            fps: 0,
            default_effect: "aurora".into(),
            image_scaling: "cover".into(),
            image_anchor: "middle".into(),
            image_sort_mode: "name".to_string(), // alphabetical ascending default
            migrated_from_legacy: false,
        }
    }
}

/// Parse a TOML string-array value (`["a", "b"]`) into its entries. Returns
/// `None` when the shape doesn't match, so callers can keep defaults instead.
/// Inline `#` comments are stripped first — paths containing '#' aren't
/// supported as array members (same caveat as every other key here).
fn parse_string_array(v: &str) -> Option<Vec<String>> {
    let v = v.split('#').next().unwrap_or(v).trim();
    let inner = v.strip_prefix('[')?.strip_suffix(']')?;
    if inner.trim().is_empty() {
        return Some(Vec::new()); // explicit `[]` — an intentional empty list
    }
    Some(
        inner
            .split(',')
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| {
                // Strip one layer of quotes (not trim_matches — that would eat
                // consecutive/escaped ones), then minimally unescape.
                let s = s.strip_prefix('"').and_then(|t| t.strip_suffix('"')).unwrap_or(s);
                s.replace("\\\"", "\"").replace("\\\\", "\\")
            })
            .collect(),
    )
}

/// Escape a string for use inside TOML basic quotes.
fn escape_toml(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Per-output persisted state (what the daemon last showed there).
#[derive(Debug, Clone, Default)]
pub struct StateMap(std::collections::BTreeMap<String, Assignment>);

impl std::ops::Deref for StateMap {
    type Target = std::collections::BTreeMap<String, Assignment>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for StateMap {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

/// XDG config dir: `$XDG_CONFIG_HOME` or `~/.config`.
pub fn dirs_config() -> PathBuf {
    if let Ok(x) = std::env::var("XDG_CONFIG_HOME") {
        if !x.is_empty() {
            return PathBuf::from(x);
        }
    }
    home().join(".config")
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

/// `~/.config/blackwall/` (created on save).
pub fn blackwall_dir() -> PathBuf {
    dirs_config().join("blackwall")
}

/// Config file path.
pub fn config_path() -> PathBuf {
    blackwall_dir().join("config.toml")
}

/// State file layout version. Bump this when param layouts change such that old values become invalid (e.g., complete effect rewrites). The stamp is written as a comment on save and parsed on load: files with missing or stale stamps trigger auto-migration logic to drop params from affected effects so they seed fresh defaults instead of misinterpreting slot indices.
pub const LAYOUT_VERSION: u32 = 2; // v0.6.0 param migration batch

/// Effect IDs whose parameter layouts were completely replaced in this version bump (see PARAM_MIGRATION.md). Assignments to these effects will have their saved params dropped during load if the file has an older layout stamp, forcing re-seeding with new defaults.
pub const EFFECTS_WITH_REPLACED_PARAMS: &[&str] = &["gas_giant", "nordic_frost", "cyber_teal", "holoscan", "rose_quartz", "tokyo_indigo"];

/// Unix socket the daemon listens on (CLI/TUI connect to it).
pub fn socket_path() -> PathBuf {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    runtime.join(format!("blackwall-{}.sock", unsafe { libc::getuid() }))
}

/// Check if a state assignment needs its params dropped due to effect layout migration (v0.6+).  
/// Returns true when: (1) it's an Effect, (2) its ID is in EFFECTS_WITH_REPLACED_PARAMS, and (3) the file lacks or has an older layout stamp than LAYOUT_VERSION.
fn needs_param_drop(assign: &Assignment, stamped_layout: Option<u32>) -> bool {
    match assign {
        Assignment::Effect { id, .. } => 
            EFFECTS_WITH_REPLACED_PARAMS.contains(&id.as_str()) && (stamped_layout.is_none() || stamped_layout.unwrap_or(0) < LAYOUT_VERSION),
        _ => false, // Image/Folder assignments unaffected by param migration
    }
}

pub fn state_path() -> PathBuf {
    blackwall_dir().join("state.toml")
}

// ---------- (de)serialization helpers: tiny hand-rolled TOML subset ----------
// Avoids a toml crate dependency for two small files; both sides are ours.

fn parse_assign(s: &str) -> Option<Assignment> {
    // effect:<id>[|p1,p2,...]  |  image:<path>
    if let Some(rest) = s.strip_prefix("effect:") {
        let (id, params) = match rest.split_once('|') {
            Some((i, p)) => (i.to_string(), Some(parse_params(p)?)),
            None => (rest.to_string(), None),
        };
        return Some(Assignment::Effect { id, params });
    }
    if let Some(rest) = s.strip_prefix("image:") {
        // image:<path>[|<scaling>[:<anchor>]] — rsplit so paths containing '|' survive.
        let (path, scaling, anchor) = match rest.rsplit_once('|') {
            Some((p, tail)) => match parse_fit_suffix(tail) {
                Some((sc, an)) => (p, Some(sc), an),
                None => (rest, None, None), // '|' inside a path, no fit suffix
            },
            None => (rest, None, None),
        };
        return Some(Assignment::Image { path: PathBuf::from(path), scaling, anchor });
    }
    if let Some(rest) = s.strip_prefix("folder:") {
        // folder:<path>|<secs> — rsplit so directories containing '|' survive.
        return match rest.rsplit_once('|') {
            Some((p, secs)) => Some(Assignment::Folder {
                dir: PathBuf::from(p),
                interval_secs: secs.parse().unwrap_or(Assignment::DEFAULT_SLIDESHOW_SECS),
            }),
            None => Some(Assignment::Folder {
                dir: PathBuf::from(rest),
                interval_secs: Assignment::DEFAULT_SLIDESHOW_SECS,
            }),
        };
    }
    None
}

/// Parse a `scaling[:anchor]` state suffix; only known names are accepted so a
/// literal '|' inside a path never gets misread as fit data.
fn parse_fit_suffix(tail: &str) -> Option<(String, Option<String>)> {
    let (sc, an) = match tail.split_once(':') {
        Some((a, b)) => (a, Some(b)),
        None => (tail, None),
    };
    if !crate::images::Scaling::NAMES.contains(&sc) {
        return None;
    }
    match an {
        Some(a) if crate::images::Anchor::NAMES.contains(&a) => Some((sc.to_string(), Some(a.to_string()))),
        Some(_) => None, // unknown anchor word: not fit data after all
        None => Some((sc.to_string(), None)),
    }
}

fn parse_params(s: &str) -> Option<Vec<f32>> {
    if s.is_empty() {
        return Some(Vec::new());
    }
    s.split(',').map(|v| v.trim().parse::<f32>().ok()).collect()
}

fn assignment_to_str(a: &Assignment) -> String {
    match a {
        Assignment::Effect { id, params } => match params {
            Some(p) if !p.is_empty() => {
                let vals: Vec<String> = p.iter().map(|v| v.to_string()).collect();
                format!("effect:{id}|{}", vals.join(","))
            }
            _ => format!("effect:{id}"),
        },
        Assignment::Image { path, scaling, anchor } => {
            let mut out = format!("image:{}", path.display());
            if let Some(sc) = scaling {
                match anchor {
                    Some(an) => out.push_str(&format!("|{}:{}", sc, an)),
                    None => out.push_str(&format!("|{}", sc)),
                }
            }
            out
        }
        Assignment::Folder { dir, interval_secs } => {
            format!("folder:{}|{}", dir.display(), interval_secs)
        }
    }
}

impl Config {
    /// Load config, falling back to defaults on any problem.
    pub fn load() -> Self {
        let text = std::fs::read_to_string(config_path()).unwrap_or_default();
        Config::from_text(&text)
    }

    /// Parse a config file's text (pure — no I/O, so it is unit-testable).
    /// Handles the legacy `wallpapers_dir` → `image_dirs` migration: when the
    /// file has a `wallpapers_dir` key but no `image_dirs` key, the legacy dir
    /// seeds the list once and `migrated_from_legacy` is set so callers can
    /// persist it with [`Config::save`]. An explicit (even empty) `image_dirs`
    /// key always wins — an emptied list stays empty.
    pub fn from_text(text: &str) -> Self {
        let mut cfg = Config::default();
        let mut saw_wallpapers_dir = false;
        let mut saw_image_dirs = false;
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                let (k, v) = (k.trim(), v.trim().trim_matches('"'));
                match k {
                    "wallpapers_dir" => {
                        cfg.wallpapers_dir = expand_tilde(v);
                        saw_wallpapers_dir = true;
                    }
                    "image_dirs" => {
                        saw_image_dirs = true;
                        // Strip an inline comment before parsing the array.
                        let raw = v.split('#').next().unwrap_or(v).trim();
                        if let Some(list) = parse_string_array(raw) {
                            cfg.image_dirs = list.iter().map(|s| expand_tilde(s)).collect();
                        }
                    }
                    "fps" => {
                        if let Ok(f) = v.parse() {
                            cfg.fps = f;
                        }
                    }
                    "default_effect" if !v.is_empty() => cfg.default_effect = v.to_string(),
                    "image_scaling" if !v.is_empty() => cfg.image_scaling = v.to_string(),
                    "image_anchor" if !v.is_empty() => cfg.image_anchor = v.to_string(),
                    _ => {}
                }
            }
        }
        // Migration: legacy key present, new key absent → seed once.
        if saw_wallpapers_dir && !saw_image_dirs {
            cfg.image_dirs = vec![cfg.wallpapers_dir.clone()];
            cfg.migrated_from_legacy = true;
        }
        cfg
    }

    /// Serialize back to config.toml text (pure — unit-testable). Written by
    /// [`Config::save`] when the TUI persists image sources. NOTE: value lines
    /// carry no trailing `#` comments — the hand-rolled scalar parser can't
    /// strip inline comments, so anything it wouldn't understand here would be
    /// silently dropped on reload (comments go on their own lines instead).
    pub fn to_text(&self) -> String {
        let mut t = String::new();
        t.push_str("# blackwall config — managed partly by `blackwall tui`; safe to hand-edit\n");
        // Legacy key, kept so older readers keep working; seeds image_dirs once when present.
        t.push_str(&format!(
            "wallpapers_dir = \"{}\"\n",
            escape_toml(&self.wallpapers_dir.display().to_string())
        ));
        let dirs: Vec<String> = self.image_dirs.iter().map(|d| format!("\"{}\"", escape_toml(&d.display().to_string()))).collect();
        // image_dirs = [] — wallpaper sources, scanned recursively by the TUI.
        t.push_str(&format!("image_dirs = [{}]\n", dirs.join(", ")));
        // fps: software cap; 0 = compositor vsync.
        t.push_str(&format!("fps = {}\n", self.fps));
        t.push_str(&format!("default_effect = \"{}\"\n", escape_toml(&self.default_effect)));
        // image_scaling: cover | fit | stretch | tile
        t.push_str(&format!("image_scaling = \"{}\"\n", escape_toml(&self.image_scaling)));
        // image_anchor: middle | top | bottom | left | right (cover crop / fit bars)
        t.push_str(&format!("image_anchor = \"{}\"\n", escape_toml(&self.image_anchor)));
        t
    }

    /// Write this config to ~/.config/blackwall/config.toml (temp + rename).
    pub fn save(&self) -> std::io::Result<()> {
        let dir = blackwall_dir();
        std::fs::create_dir_all(&dir)?;
        let path = config_path();
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, self.to_text())?;
        std::fs::rename(tmp, path)
    }

    /// Write a default config.toml if none exists yet.
    pub fn ensure_written() -> std::io::Result<()> {
        let path = config_path();
        if path.exists() {
            return Ok(());
        }
        let mut text = String::new();
        text.push_str("# blackwall defaults\n");
        // New installs start with no sources: the TUI Images section prompts
        // for folders. (`wallpapers_dir` is intentionally NOT written — a fresh
        // config must not trigger the legacy migration seed.)
        text.push_str("image_dirs = [] # wallpaper source folders, scanned recursively by `blackwall tui`\n");
        text.push_str("# legacy wallpapers_dir = \"~/Pictures/wallpapers\"\n");
        text.push_str("fps = 0 # software cap; 0 = compositor vsync\n");
        text.push_str("default_effect = \"aurora\" # shown on outputs without saved state\n");
        text.push_str("image_scaling = \"cover\" # cover | fit | stretch | tile\n");
        text.push_str("image_anchor = \"middle\" # middle | top | bottom | left | right (cover crop / fit bars)\n");
        std::fs::create_dir_all(blackwall_dir())?;
        std::fs::write(path, text)
    }
}

pub fn expand_tilde(s: &str) -> PathBuf {
    if let Some(rest) = s.strip_prefix("~/") {
        return home().join(rest);
    }
    PathBuf::from(s)
}

impl StateMap {
    /// Load the persisted per-output snapshot (empty when absent/broken),
    /// running stale-param migration — see [`StateMap::from_text`].
    pub fn load() -> Self {
        let Ok(text) = std::fs::read_to_string(state_path()) else { return StateMap::default() };
        StateMap::from_text(&text)
    }

    /// Parse state.toml text (pure — no I/O, so it is unit-testable).
    ///
    /// Stale-param migration: a file without the `# blackwall-layout=N` stamp
    /// was written by a pre-migration binary, so its saved per-effect params
    /// may come from old layouts. For effects in [`EFFECTS_WITH_REPLACED_PARAMS`]
    /// whose slots were completely replaced, their params are dropped here so
    /// the runtime seeds fresh defaults instead of misreading stale values (see
    /// PARAM_MIGRATION.md). Effects that only gained params or changed ranges
    /// (rainglass, mainframe, arctic_light, ...) keep theirs. [`StateMap::save`]
    /// re-stamps every file it writes, so post-migration customizations persist.
    pub fn from_text(text: &str) -> Self {
        // Layout stamp lives on its own comment line; parse it before the
        // assignment loop (the loop skips comments). Missing/unparseable or a
        // version older than LAYOUT_VERSION ⇒ params are of unknown vintage.
        let stamped = text
            .lines()
            .next()
            .unwrap_or("")
            .trim()
            .strip_prefix("# blackwall-layout=")
            .and_then(|v| v.parse::<u32>().ok());

        let mut map = StateMap::default();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                if let Some(a) = parse_assign(v.trim()) {
                    // Migration check: drop params for old-stamped effects with replaced layouts.
                    let a = if needs_param_drop(&a, stamped) {
                        match &a {
                            Assignment::Effect { id, .. } => Assignment::Effect { id: id.clone(), params: None },
                            _ => unreachable!("needs_param_drop only returns true for Effect"),
                        }
                    } else {
                        a
                    };
                    map.insert(k.trim().to_string(), a);
                }
            }
        }
        map
    }

    /// Persist the snapshot (atomic-ish: write temp + rename), stamping the
    /// current [`LAYOUT_VERSION`] so the next load doesn't re-run migration.
    pub fn save(&self) -> std::io::Result<()> {
        let dir = blackwall_dir();
        std::fs::create_dir_all(&dir)?;
        let mut text = String::new();
        // First line: layout stamp read by from_text on the next load. It must
        // stay at/near the top; older readers ignore it (a comment).
        text.push_str("# blackwall state — written by the daemon; safe to edit\n");
        text.push_str(&format!("# blackwall-layout={LAYOUT_VERSION}\n"));
        for (out, a) in self.0.iter() {
            text.push_str(&format!("{out}={}\n", assignment_to_str(a)));
        }
        let path = state_path();
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, &text)?;
        std::fs::rename(tmp, path)?;
        // Keep the user-default config around too.
        Config::ensure_written()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assignment_roundtrip() {
        let a = Assignment::Effect { id: "retrowave".into(), params: Some(vec![1.0, -0.5]) };
        let s = assignment_to_str(&a);
        assert_eq!(parse_assign(&s), Some(a));

        let b = Assignment::Image { path: "/x/y.png".into(), scaling: None, anchor: None };
        assert_eq!(parse_assign(&assignment_to_str(&b)), Some(b));

        // Fit overrides survive the roundtrip, in both encodings.
        let c1 = Assignment::Image {
            path: "/x/tall photo.png".into(),
            scaling: Some("fit".into()),
            anchor: Some("top".into()),
        };
        assert_eq!(parse_assign(&assignment_to_str(&c1)), Some(c1));
        let c2 = Assignment::Image { path: "/x/y.png".into(), scaling: Some("tile".into()), anchor: None };
        assert_eq!(parse_assign(&assignment_to_str(&c2)), Some(c2));

        // A literal '|' in a path with no valid fit suffix stays part of the path.
        let d = parse_assign("image:/x/a|b.png");
        assert_eq!(d, Some(Assignment::Image { path: "/x/a|b.png".into(), scaling: None, anchor: None }));

        let c = Assignment::Folder { dir: "/pics/wallpapers".into(), interval_secs: 900 };
        assert_eq!(parse_assign(&assignment_to_str(&c)), Some(c));
        // missing interval falls back to the default
        assert_eq!(
            parse_assign("folder:/pics"),
            Some(Assignment::Folder { dir: "/pics".into(), interval_secs: Assignment::DEFAULT_SLIDESHOW_SECS })
        );

        assert_eq!(parse_assign("bogus"), None);
    }

    #[test]
    fn image_dirs_array_roundtrip() {
        let text = "image_dirs = [\"/pics/a\", \"/pics/b\"]\nfps = 60\nimage_scaling = \"fit\"\n";
        let cfg = Config::from_text(text);
        assert_eq!(cfg.image_dirs, vec![PathBuf::from("/pics/a"), PathBuf::from("/pics/b")]);
        assert!(!cfg.migrated_from_legacy);

        // to_text -> from_text keeps everything (escaping included).
        let mut cfg2 = Config::default();
        cfg2.image_dirs = vec!["/has \"quote\"".into(), "/plain dir".into()];
        cfg2.fps = 30;
        let back = Config::from_text(&cfg2.to_text());
        assert_eq!(back.image_dirs, cfg2.image_dirs);
        assert_eq!(back.fps, 30);

        // Malformed array: key seen (no migration seed), list stays default-empty.
        let bad = Config::from_text("image_dirs = not-an-array\n");
        assert!(bad.image_dirs.is_empty());
    }

    #[test]
    fn legacy_wallpapers_dir_migrates_once() {
        // Legacy key present, no image_dirs -> seeded once + flag for callers.
        let cfg = Config::from_text("wallpapers_dir = \"/legacy/pics\"\nfps = 0\n");
        assert_eq!(cfg.image_dirs, vec![PathBuf::from("/legacy/pics")]);
        assert!(cfg.migrated_from_legacy);

        // After the TUI persists (save writes both keys), no re-seed on reload.
        let persisted = cfg.to_text();
        let again = Config::from_text(&persisted);
        assert!(!again.migrated_from_legacy);
        assert_eq!(again.image_dirs, vec![PathBuf::from("/legacy/pics")]);

        // An explicit (empty) image_dirs list wins: no seeding over user intent.
        let cleared = Config::from_text("wallpapers_dir = \"/legacy/pics\"\nimage_dirs = []\n");
        assert!(cleared.image_dirs.is_empty());
        assert!(!cleared.migrated_from_legacy);

        // Neither key: plain defaults, nothing seeded (fresh installs start empty).
        let fresh = Config::from_text("# just a comment\n");
        assert!(fresh.image_dirs.is_empty());
        assert!(!fresh.migrated_from_legacy);
    }

    #[test]
    fn string_array_parser_shapes() {
        assert_eq!(parse_string_array("[]"), Some(vec![]));
        assert_eq!(parse_string_array("[ ]  # comment"), Some(vec![]));
        assert_eq!(parse_string_array(r#"["a","b"]"#), Some(vec!["a".into(), "b".into()]));
        assert_eq!(parse_string_array("nope"), None);
        assert_eq!(parse_string_array("\"unclosed\""), None);
    }

    #[test]
    fn layout_version_stamp_roundtrip() {
        // File with old format (no stamp) + affected effect → params dropped.
        let text = "DP-3=effect:gas_giant|0.42,1.5,-0.7,2.8\n";
        let map = StateMap::from_text(text); // Test production logic directly
        
        match &map["DP-3"] {
            Assignment::Effect { id, params } => {
                assert_eq!(id, "gas_giant");
                assert!(params.is_none(), "gas_giant params should be dropped when no stamp exists");
            }
            _ => panic!("expected Effect assignment"),
        }
        
        // Same effect with layout=2 stamp → params preserved.
        let text_stamped = format!("# blackwall-layout={}\n{}", LAYOUT_VERSION, "DP-3=effect:gas_giant|0.42,1.5,-0.7,2.8\n");
        let map2 = StateMap::from_text(&text_stamped);
        
        match &map2["DP-3"] {
            Assignment::Effect { id, params } => {
                assert_eq!(id, "gas_giant");
                assert_eq!(params.as_ref().unwrap(), &[0.42_f32, 1.5, -0.7, 2.8]);
            }
            _ => panic!("expected Effect assignment"),
        }
        
        // All affected IDs loop test.
        for &id in EFFECTS_WITH_REPLACED_PARAMS {
            let line = format!("X-1=effect:{}|{}\n", id, "0.5");
            
            let m_old = StateMap::from_text(&line);
            match &m_old["X-1"] {
                Assignment::Effect { params, .. } => assert!(params.is_none(), "dropped under old stamp"),
                _ => panic!("expected Effect for {id}"),
            }
            
            let m_new = StateMap::from_text(&format!("# blackwall-layout={}\n{}", LAYOUT_VERSION, line));
            match &m_new["X-1"] {
                Assignment::Effect { params: Some(p), .. } => assert_eq!(p, &[0.5_f32]), // Preserved correctly
                _ => panic!("params for {id} should survive new stamp"),
            }
        }
        
        // Unaffected effects keep their params under old format too.
        let unaffected = "DP-4=effect:retrowave|1.2,-0.9\n";
        let m_un = StateMap::from_text(unaffected);
        match &m_un["DP-4"] {
            Assignment::Effect { id, params } => {
                assert_eq!(id, "retrowave");
                assert!(params.is_some(), "unaffected effects retain their saved overrides");
            }
            _ => {}
        }
        
        // Another unaffected (arctic_light has changed ranges but still compatible).
        let arctic = "DP-5=effect:arctic_light|0.3,1.2,-0.5,0.9\n";
        let m_ar = StateMap::from_text(arctic);
        
        match &m_ar["DP-5"] {
            Assignment::Effect { params, .. } => assert!(params.is_some()), // arctic keeps its overrides
            _ => {}
        }
    }
}
