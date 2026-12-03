//! Editor-level RusTudio Addons integration (Desktop & Web).
//!
//! Manages the live [`rustudio_addons::AddonRegistry`], applies the active UI
//! theme to `rustudio_engine::theme`, exposes optional `StudioStyleGuideColor`
//! overrides to Roblox plugins (`plugin_host/api_theme.rs`), and backs the
//! `File > Manage Addons…` modal and `Studio Settings > rustudio` theme picker.

pub mod ui;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{OnceLock, RwLock};

use egui::Color32;
use rustudio_addons::{
    AddonRegistry, AddonSource, Appearance, DEFAULT_UI_THEME_ID, Diagnostic, DiagnosticLevel,
    DiscoveryConfig, LoadedAddon, RegisteredUiTheme, Rgba, UiTheme, env_disables_addons,
};
use rustudio_engine::theme::{self, Appearance as EngineAppearance, UiThemePalette};

struct AddonsState {
    config: DiscoveryConfig,
    registry: AddonRegistry,
    active_ui_theme_id: String,
    active_style_guide: HashMap<String, [[f32; 3]; 5]>,
}

static STATE: OnceLock<RwLock<AddonsState>> = OnceLock::new();

fn state() -> &'static RwLock<AddonsState> {
    STATE.get_or_init(|| {
        let config = DiscoveryConfig::builtins_only();
        let registry = AddonRegistry::discover(&config);
        RwLock::new(AddonsState {
            config,
            registry,
            active_ui_theme_id: DEFAULT_UI_THEME_ID.to_string(),
            active_style_guide: HashMap::new(),
        })
    })
}

/// Builds a [`DiscoveryConfig`] from CLI flags, environment variables and
/// interactive/deterministic run state.
pub fn discovery_config_for_harness(
    harness: &crate::app::Harness,
    interactive: bool,
) -> DiscoveryConfig {
    let deterministic = std::env::var_os("RUSTUDIO_DETERMINISTIC").is_some();
    let env_no_addons = env_disables_addons(std::env::var("RUSTUDIO_NO_ADDONS").ok().as_deref());
    DiscoveryConfig {
        interactive,
        deterministic,
        no_addons: harness.no_addons || env_no_addons,
        with_addons: harness.with_addons,
        extra_dirs: harness.addon_dirs.clone(),
        user_dir: None,
    }
}

/// Initializes the addon registry at startup and applies the configured UI theme.
pub fn init(config: DiscoveryConfig) {
    let registry = AddonRegistry::discover(&config);
    log_diagnostics(&registry);
    let desired = rustudio_core::rustudio_settings::addon_ui_theme();
    let chosen = registry
        .find_ui_theme(&desired)
        .unwrap_or_else(|| registry.default_ui_theme());
    let active_id = chosen.theme.id.clone();
    let palette = to_engine_palette(&chosen.theme);
    let style_guide = convert_style_guide(&chosen.theme.studio_style_guide);

    {
        let mut s = state().write().unwrap();
        s.config = config;
        s.active_ui_theme_id = active_id;
        s.active_style_guide = style_guide;
        s.registry = registry;
    }

    // Only bump theme rev if different from the initial Studio Dark default,
    // preserving exact startup state when using default Studio Dark.
    if palette != theme::palette() {
        theme::set_palette(&palette);
    }
}

/// Re-scans all configured addon directories and re-applies the active UI theme.
/// Returns the number of loaded addons.
pub fn reload() -> usize {
    let (config, desired) = {
        let s = state().read().unwrap();
        (s.config.clone(), s.active_ui_theme_id.clone())
    };
    let registry = AddonRegistry::discover(&config);
    log_diagnostics(&registry);
    let chosen = registry
        .find_ui_theme(&desired)
        .unwrap_or_else(|| registry.default_ui_theme());
    let active_id = chosen.theme.id.clone();
    let palette = to_engine_palette(&chosen.theme);
    let style_guide = convert_style_guide(&chosen.theme.studio_style_guide);
    let count = registry.addons().len();

    {
        let mut s = state().write().unwrap();
        s.active_ui_theme_id = active_id;
        s.active_style_guide = style_guide;
        s.registry = registry;
    }
    theme::set_palette(&palette);
    count
}

/// Switches the active UI theme live (updating `rustudio_engine::theme` and
/// persisting `addon_ui_theme` in `rustudio-settings.json` / `localStorage`).
pub fn select_ui_theme(id: &str) -> bool {
    let (palette, style_guide, active_id) = {
        let s = state().read().unwrap();
        let Some(entry) = s.registry.find_ui_theme(id) else {
            return false;
        };
        (
            to_engine_palette(&entry.theme),
            convert_style_guide(&entry.theme.studio_style_guide),
            entry.theme.id.clone(),
        )
    };
    {
        let mut s = state().write().unwrap();
        s.active_ui_theme_id = active_id.clone();
        s.active_style_guide = style_guide;
    }
    rustudio_core::rustudio_settings::set_addon_ui_theme(&active_id);
    theme::set_palette(&palette);
    true
}

/// Returns the currently active UI theme id.
pub fn active_ui_theme_id() -> String {
    state().read().unwrap().active_ui_theme_id.clone()
}

/// Lists `(theme_id, display_name, appearance)` for all discovered UI themes.
pub fn ui_theme_choices() -> Vec<(String, String, Appearance)> {
    let s = state().read().unwrap();
    s.registry
        .ui_themes()
        .iter()
        .map(|t| (t.theme.id.clone(), t.theme.name.clone(), t.theme.appearance))
        .collect()
}

/// Optional per-`StudioStyleGuideColor` override provided by the active UI theme.
pub fn studio_style_guide_override(color_name: &str, modifier: usize) -> Option<[f32; 3]> {
    let s = state().read().unwrap();
    s.active_style_guide
        .get(color_name)
        .map(|row| row[modifier.min(4)])
}

/// Snapshot of registry state cloned for lock-free UI rendering.
#[derive(Clone, Debug)]
pub struct AddonsSnapshot {
    pub addons: Vec<LoadedAddon>,
    pub ui_themes: Vec<RegisteredUiTheme>,
    pub diagnostics: Vec<Diagnostic>,
    pub active_ui_theme_id: String,
    pub addons_dir: PathBuf,
    pub user_dir_scanned: bool,
    pub no_addons: bool,
}

pub fn snapshot() -> AddonsSnapshot {
    let s = state().read().unwrap();
    AddonsSnapshot {
        addons: s.registry.addons().to_vec(),
        ui_themes: s.registry.ui_themes().to_vec(),
        diagnostics: s.registry.diagnostics().to_vec(),
        active_ui_theme_id: s.active_ui_theme_id.clone(),
        addons_dir: s.registry.addons_dir().to_path_buf(),
        user_dir_scanned: s.registry.user_dir_scanned(),
        no_addons: s.config.no_addons,
    }
}

/// Creates `<data>/rustudio/addons/` if missing and opens it in the OS file manager.
#[cfg(not(target_arch = "wasm32"))]
pub fn open_addons_folder() -> Result<PathBuf, String> {
    let dir = state().read().unwrap().registry.addons_dir().to_path_buf();
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    let opener = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    if std::env::var_os("RUSTUDIO_NO_OPEN").is_none() {
        std::process::Command::new(opener)
            .arg(&dir)
            .spawn()
            .map_err(|e| format!("could not open {}: {e}", dir.display()))?;
    }
    Ok(dir)
}

#[inline]
pub fn rgba_to_color32(c: Rgba) -> Color32 {
    let [r, g, b, a] = c.to_array();
    if a == 255 {
        Color32::from_rgb(r, g, b)
    } else {
        Color32::from_rgba_unmultiplied(r, g, b, a)
    }
}

/// Converts a declarative [`UiTheme`] into the engine's lock-free [`UiThemePalette`].
pub fn to_engine_palette(t: &UiTheme) -> UiThemePalette {
    UiThemePalette {
        appearance: match t.appearance {
            Appearance::Dark => EngineAppearance::Dark,
            Appearance::Light => EngineAppearance::Light,
        },
        bg: rgba_to_color32(t.bg),
        panel: rgba_to_color32(t.panel),
        panel_alt: rgba_to_color32(t.panel_alt),
        panel_dark: rgba_to_color32(t.panel_dark),
        menu_bar: rgba_to_color32(t.menu_bar),
        active_tab: rgba_to_color32(t.active_tab),
        divider: rgba_to_color32(t.divider),
        text: rgba_to_color32(t.text),
        text_dim: rgba_to_color32(t.text_dim),
        accent: rgba_to_color32(t.accent),
        select: rgba_to_color32(t.select),
        select_bg: rgba_to_color32(t.select_bg),
        hover_bg: rgba_to_color32(t.hover_bg),
        hover_3d: rgba_to_color32(t.hover_3d),
        faint_bg: rgba_to_color32(t.faint_bg),
        warn: rgba_to_color32(t.warn),
        error: rgba_to_color32(t.error),
        success: rgba_to_color32(t.success),
        selection_text: rgba_to_color32(t.selection_text),
        device_bar_bg: rgba_to_color32(t.device_bar_bg),
        device_pill_bg: rgba_to_color32(t.device_pill_bg),
        device_pill_open_bg: rgba_to_color32(t.device_pill_open_bg),
        device_frame_body: rgba_to_color32(t.device_frame_body),
        device_frame_body_grey: rgba_to_color32(t.device_frame_body_grey),
        device_side_button: rgba_to_color32(t.device_side_button),
        device_bezel_feature: rgba_to_color32(t.device_bezel_feature),
        device_chip_bg: rgba_to_color32(t.device_chip_bg),
        corner_radius_window: t.corner_radius_window,
        corner_radius_widget: t.corner_radius_widget,
        item_spacing: t.item_spacing,
        button_padding: t.button_padding,
        tab_bar_height: t.tab_bar_height,
        dock_separator_width: t.dock_separator_width,
    }
}

fn convert_style_guide(src: &HashMap<String, [Rgba; 5]>) -> HashMap<String, [[f32; 3]; 5]> {
    src.iter()
        .map(|(k, row)| (k.clone(), row.map(Rgba::to_rgb_f32)))
        .collect()
}

fn log_diagnostics(reg: &AddonRegistry) {
    for d in reg.diagnostics() {
        match d.level {
            DiagnosticLevel::Warning => log::warn!("addons [{}]: {}", d.source, d.message),
            DiagnosticLevel::Error => log::error!("addons [{}]: {}", d.source, d.message),
        }
    }
}

pub(crate) fn source_detail(source: &AddonSource) -> String {
    match source {
        AddonSource::BuiltIn => "Built-in".into(),
        AddonSource::UserDir(p) => p.display().to_string(),
        AddonSource::CliDir(p) => format!("--addon {}", p.display()),
    }
}

#[cfg(test)]
pub(crate) static THEME_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn studio_dark_addon_matches_engine_default_palette_exactly() {
        let reg = AddonRegistry::discover(&DiscoveryConfig::builtins_only());
        let dark = reg.find_ui_theme(DEFAULT_UI_THEME_ID).unwrap();
        assert_eq!(
            to_engine_palette(&dark.theme),
            UiThemePalette::studio_dark(),
            "built-in Studio Dark must match engine default palette bit-for-bit"
        );
    }

    #[test]
    fn select_ui_theme_switches_and_restores_live() {
        let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let rev0 = theme::rev();
        assert!(select_ui_theme(rustudio_addons::STUDIO_LIGHT_THEME_ID));
        assert!(theme::rev() > rev0);
        assert_eq!(theme::appearance(), EngineAppearance::Light);
        assert_eq!(active_ui_theme_id(), rustudio_addons::STUDIO_LIGHT_THEME_ID);
        #[cfg(not(target_arch = "wasm32"))]
        assert_eq!(crate::plugin_host::api::theme::theme_name(), "Light");

        assert!(!select_ui_theme("nonexistent.theme"));

        assert!(select_ui_theme(DEFAULT_UI_THEME_ID));
        assert_eq!(theme::appearance(), EngineAppearance::Dark);
        assert_eq!(theme::palette(), UiThemePalette::studio_dark());
        #[cfg(not(target_arch = "wasm32"))]
        assert_eq!(crate::plugin_host::api::theme::theme_name(), "Dark");
    }
}
