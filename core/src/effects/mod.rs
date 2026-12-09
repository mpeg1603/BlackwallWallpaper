//! Effect registry. Each effect is a WGSL fragment shader (baked into the binary)
//! driven only by shared uniforms — fully resolution/aspect-ratio agnostic:
//! all math happens in normalized coordinates derived from `u_resolution`.

mod aurora;
mod blackwall;
mod retrowave;
mod test_pattern;

/// One tunable knob of an effect, mapped to a uniform `params` slot.
pub struct EffectParam {
    /// Display name in the TUI/CLI.
    pub name: &'static str,
    pub min: f32,
    pub max: f32,
    /// Default value; seeded into uniforms on run/export start.
    pub def: f32,
}

/// A registered wallpaper effect.
pub struct Effect {
    /// Stable identifier used on the CLI/TUI (`blackwall run <id>`).
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    /// WGSL fragment shader source; must export `fn fs_main(...) -> vec4<f32>`.
    pub wgsl: &'static str,
    /// Tunable parameters, in order, mapped to uniform slots p0.x, p0.y, ... (max 8).
    pub params: &'static [EffectParam],
}

/// Seed a uniforms block with an effect's default parameter values.
pub fn seed_params(effect: &Effect, u: &mut crate::engine::Uniforms) {
    u.reset_params();
    for (i, p) in effect.params.iter().enumerate().take(8) {
        u.params[i] = p.def;
    }
}

mod crtstatic;
mod digitalrain;
mod galaxy;
mod hyperspace;
mod ocean;
mod plasma;
mod rainglass;
mod darknet;

// Cyberpunk batch — new effects.
mod mainframe;
mod nightcity;
mod datamosh;
mod lighttrails;
mod lissajous;
mod chrome;
mod synapse;
mod embers;
mod holoscan;
mod searchlight;

/// All built-in effects.
pub fn all() -> &'static [Effect] {
    &[
        aurora::EFFECT,
        blackwall::EFFECT,
        darknet::EFFECT,
        retrowave::EFFECT,
        test_pattern::EFFECT,
        crtstatic::EFFECT,
        digitalrain::EFFECT,
        galaxy::EFFECT,
        hyperspace::EFFECT,
        ocean::EFFECT,
        plasma::EFFECT,
        rainglass::EFFECT,
        mainframe::EFFECT,
        nightcity::EFFECT,
        datamosh::EFFECT,
        lighttrails::EFFECT,
        lissajous::EFFECT,
        chrome::EFFECT,
        synapse::EFFECT,
        embers::EFFECT,
        holoscan::EFFECT,
        searchlight::EFFECT,
    ]
}

/// Look up an effect by id (case-insensitive).
pub fn get(id: &str) -> Option<&'static Effect> {
    all().iter().find(|e| e.id.eq_ignore_ascii_case(id))
}