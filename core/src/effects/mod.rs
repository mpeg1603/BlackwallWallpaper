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
    /// Tunable parameters, in order, mapped to uniform slots p0.x, p0.y, ... (max 16).
    pub params: &'static [EffectParam],
}

/// Seed a uniforms block with an effect's default parameter values.
pub fn seed_params(effect: &Effect, u: &mut crate::engine::Uniforms) {
    u.reset_params();
    for (i, p) in effect.params.iter().enumerate().take(16) {
        u.params[i] = p.def;
    }
}

mod crtstatic;
mod digitalrain;
mod gasgiant;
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

// ThemeSwitcher batch — one bespoke effect per TS default theme palette.
mod plum_gold;
mod amber_dusk;
mod sakura_blush;
mod nordic_frost;
mod cyber_teal;
mod emerald_pine;
mod rose_quartz;
mod cobalt_steel;
mod crimson_noir;
mod mauve_mist;
mod obsidian_mono;
mod orchid_dusk;
mod arctic_light;
mod warm_paper;
mod sunset_synth;
mod solar_terracotta;
mod tokyo_indigo;
mod amethyst_night;
mod violet;
mod pink_violet;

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
        gasgiant::EFFECT,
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
        plum_gold::EFFECT,
        amber_dusk::EFFECT,
        sakura_blush::EFFECT,
        nordic_frost::EFFECT,
        cyber_teal::EFFECT,
        emerald_pine::EFFECT,
        rose_quartz::EFFECT,
        cobalt_steel::EFFECT,
        crimson_noir::EFFECT,
        mauve_mist::EFFECT,
        obsidian_mono::EFFECT,
        orchid_dusk::EFFECT,
        arctic_light::EFFECT,
        warm_paper::EFFECT,
        sunset_synth::EFFECT,
        solar_terracotta::EFFECT,
        tokyo_indigo::EFFECT,
        amethyst_night::EFFECT,
        violet::EFFECT,
        pink_violet::EFFECT,
    ]
}

/// Look up an effect by id (case-insensitive).
pub fn get(id: &str) -> Option<&'static Effect> {
    all().iter().find(|e| e.id.eq_ignore_ascii_case(id))
}

/// Builder for an effect's baked companion GPU resources (see
/// [`crate::engine::EffectRes`]). Effects absent from this list are pure
/// fragment shaders and need no extra resources. Called once per pipeline build,
/// never on the render hot path.
pub fn res_builder(id: &str) -> Option<crate::engine::ResBuilder> {
    match id {
        "retrowave" => Some(retrowave::build_gpu_res),
        "datamosh" => Some(datamosh::build_gpu_res),
        _ => None,
    }
}