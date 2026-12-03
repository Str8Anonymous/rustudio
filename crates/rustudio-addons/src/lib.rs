//! Pure-Rust addon manifest schema, declarative UI themes, built-in theme
//! addons and discovery registry for RusTudio (Desktop & Web).

pub mod builtins;
pub mod manifest;
pub mod registry;
pub mod ui_theme;

pub use builtins::{
    BUILTIN_ADDONS, BuiltinAddon, DEFAULT_UI_THEME_ID, HIGH_CONTRAST_THEME_ID,
    STUDIO_LIGHT_THEME_ID,
};
pub use manifest::{
    AddonManifest, Contributes, PermissionsSpec, Platform, RuntimeSpec, SCHEMA_VERSION,
    validate_addon_id, validate_relative_path,
};
pub use registry::{
    AddonRegistry, AddonSource, Diagnostic, DiagnosticLevel, DiscoveryConfig, LoadedAddon,
    RegisteredUiTheme, default_addons_dir, env_disables_addons,
};
pub use ui_theme::{Appearance, Rgba, UiTheme};
