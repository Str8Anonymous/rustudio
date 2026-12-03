//! Addon discovery, deterministic gating, non-fatal diagnostics and registry.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::builtins::{BUILTIN_ADDONS, DEFAULT_UI_THEME_ID};
use crate::manifest::AddonManifest;
use crate::ui_theme::UiTheme;

/// Where a loaded addon came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddonSource {
    BuiltIn,
    UserDir(PathBuf),
    CliDir(PathBuf),
}

impl AddonSource {
    pub fn label(&self) -> &'static str {
        match self {
            AddonSource::BuiltIn => "Built-in",
            AddonSource::UserDir(_) => "User",
            AddonSource::CliDir(_) => "CLI",
        }
    }
}

/// Severity of a non-fatal load diagnostic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiagnosticLevel {
    Warning,
    Error,
}

/// Non-fatal manifest or contribution load diagnostic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub level: DiagnosticLevel,
    pub source: String,
    pub message: String,
}

/// A discovered and parsed addon package.
#[derive(Clone, Debug)]
pub struct LoadedAddon {
    pub manifest: AddonManifest,
    pub source: AddonSource,
    pub ui_theme_ids: Vec<String>,
}

/// A registered UI theme contributed by a loaded addon.
#[derive(Clone, Debug)]
pub struct RegisteredUiTheme {
    pub addon_id: String,
    pub addon_name: String,
    pub source: AddonSource,
    pub theme: UiTheme,
}

/// Controls which addon sources are scanned during discovery.
#[derive(Clone, Debug)]
pub struct DiscoveryConfig {
    /// True for interactive runs driven by a user (`layout_store::enabled` on Desktop, `true` on Web).
    pub interactive: bool,
    /// True when `RUSTUDIO_DETERMINISTIC` is set.
    pub deterministic: bool,
    /// True when `--no-addons` or `RUSTUDIO_NO_ADDONS=1` disables all user addons.
    pub no_addons: bool,
    /// True when `--with-addons` explicitly opts into user addons even in deterministic/harness runs.
    pub with_addons: bool,
    /// Explicit `--addon <DIR>` paths loaded for this run (unless `no_addons` is true).
    pub extra_dirs: Vec<PathBuf>,
    /// Override user addons folder (defaults to `default_addons_dir()`).
    pub user_dir: Option<PathBuf>,
}

impl DiscoveryConfig {
    /// Built-in addons only (used by unit tests and safe fallback).
    pub fn builtins_only() -> Self {
        Self {
            interactive: false,
            deterministic: true,
            no_addons: true,
            with_addons: false,
            extra_dirs: Vec::new(),
            user_dir: None,
        }
    }

    /// Web configuration (built-in addons; user addons hydrated separately via browser storage in Milestone 1).
    pub fn web() -> Self {
        Self {
            interactive: true,
            deterministic: false,
            no_addons: false,
            with_addons: false,
            extra_dirs: Vec::new(),
            user_dir: None,
        }
    }

    /// Resolves whether user addons in `<data>/rustudio/addons/` should be auto-discovered.
    pub fn should_load_user_dir(&self) -> bool {
        if self.no_addons {
            return false;
        }
        self.with_addons || (self.interactive && !self.deterministic)
    }

    /// Resolves whether explicit `--addon <DIR>` paths should be loaded.
    pub fn should_load_extra_dirs(&self) -> bool {
        !self.no_addons && !self.extra_dirs.is_empty()
    }

    /// Effective user addons directory path.
    pub fn effective_user_dir(&self) -> PathBuf {
        self.user_dir.clone().unwrap_or_else(default_addons_dir)
    }
}

/// Returns true if `RUSTUDIO_NO_ADDONS` env value requests disabling user addons.
pub fn env_disables_addons(val: Option<&str>) -> bool {
    match val.map(str::trim) {
        Some(v) if !v.is_empty() => {
            !(v == "0" || v.eq_ignore_ascii_case("false") || v.eq_ignore_ascii_case("off"))
        }
        _ => false,
    }
}

/// Default Desktop user addons folder (`RUSTUDIO_ADDONS_DIR` if set and non-empty,
/// else `<data>/rustudio/addons`).
pub fn default_addons_dir() -> PathBuf {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(dir) = std::env::var_os("RUSTUDIO_ADDONS_DIR").filter(|v| !v.is_empty()) {
        return PathBuf::from(dir);
    }
    rustudio_core::paths::data().join("rustudio").join("addons")
}

/// Registry of all built-in and discovered addons and their UI themes.
#[derive(Clone, Debug)]
pub struct AddonRegistry {
    addons: Vec<LoadedAddon>,
    ui_themes: Vec<RegisteredUiTheme>,
    diagnostics: Vec<Diagnostic>,
    user_dir_scanned: bool,
    addons_dir: PathBuf,
}

impl AddonRegistry {
    /// Discovers built-in and (when allowed by `config`) Desktop user/CLI addons.
    /// Never fails or panics on malformed manifests or themes; all issues are
    /// recorded in [`AddonRegistry::diagnostics`].
    pub fn discover(config: &DiscoveryConfig) -> Self {
        let addons_dir = config.effective_user_dir();
        let mut reg = Self {
            addons: Vec::new(),
            ui_themes: Vec::new(),
            diagnostics: Vec::new(),
            user_dir_scanned: false,
            addons_dir: addons_dir.clone(),
        };
        let mut seen_addon_ids: HashSet<String> = HashSet::new();
        let mut seen_theme_ids: HashSet<String> = HashSet::new();

        // 1. Always load bundled built-ins first so user addons can never shadow them.
        for builtin in BUILTIN_ADDONS {
            match AddonManifest::parse_toml(builtin.manifest_toml) {
                Ok(manifest) => {
                    seen_addon_ids.insert(manifest.id.clone());
                    let mut theme_ids = Vec::new();
                    let multi = manifest.contributes.ui_themes.len() > 1;
                    for rel in &manifest.contributes.ui_themes {
                        let Some((_, src)) = builtin.files.iter().find(|(p, _)| p == rel) else {
                            reg.diagnostics.push(Diagnostic {
                                level: DiagnosticLevel::Error,
                                source: format!("builtin:{}", manifest.id),
                                message: format!("missing embedded theme file {rel:?}"),
                            });
                            continue;
                        };
                        let fallback_id = default_theme_id(&manifest.id, rel, multi);
                        match UiTheme::parse_toml(src, &fallback_id, &manifest.name) {
                            Ok((theme, warnings)) => {
                                for w in warnings {
                                    reg.diagnostics.push(Diagnostic {
                                        level: DiagnosticLevel::Warning,
                                        source: format!("builtin:{}:{rel}", manifest.id),
                                        message: w,
                                    });
                                }
                                if seen_theme_ids.insert(theme.id.clone()) {
                                    theme_ids.push(theme.id.clone());
                                    reg.ui_themes.push(RegisteredUiTheme {
                                        addon_id: manifest.id.clone(),
                                        addon_name: manifest.name.clone(),
                                        source: AddonSource::BuiltIn,
                                        theme,
                                    });
                                }
                            }
                            Err(e) => {
                                reg.diagnostics.push(Diagnostic {
                                    level: DiagnosticLevel::Error,
                                    source: format!("builtin:{}:{rel}", manifest.id),
                                    message: e,
                                });
                            }
                        }
                    }
                    reg.addons.push(LoadedAddon {
                        manifest,
                        source: AddonSource::BuiltIn,
                        ui_theme_ids: theme_ids,
                    });
                }
                Err(e) => {
                    reg.diagnostics.push(Diagnostic {
                        level: DiagnosticLevel::Error,
                        source: "builtin".into(),
                        message: e,
                    });
                }
            }
        }

        // 2. Desktop user directory & CLI `--addon` directories.
        #[cfg(not(target_arch = "wasm32"))]
        {
            if config.should_load_user_dir() {
                reg.user_dir_scanned = true;
                reg.scan_parent_dir(&addons_dir, &mut seen_addon_ids, &mut seen_theme_ids);
            }
            if config.should_load_extra_dirs() {
                for dir in &config.extra_dirs {
                    reg.load_addon_dir(
                        dir,
                        AddonSource::CliDir(dir.clone()),
                        &mut seen_addon_ids,
                        &mut seen_theme_ids,
                    );
                }
            }
        }

        reg
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn scan_parent_dir(
        &mut self,
        parent: &Path,
        seen_addon_ids: &mut HashSet<String>,
        seen_theme_ids: &mut HashSet<String>,
    ) {
        if !parent.is_dir() {
            return;
        }
        let entries = match std::fs::read_dir(parent) {
            Ok(rd) => rd,
            Err(e) => {
                self.diagnostics.push(Diagnostic {
                    level: DiagnosticLevel::Warning,
                    source: parent.display().to_string(),
                    message: format!("could not read addons directory: {e}"),
                });
                return;
            }
        };
        let mut subdirs: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_dir())
            .collect();
        subdirs.sort();
        for dir in subdirs {
            if !dir.join("addon.toml").is_file() {
                continue;
            }
            self.load_addon_dir(
                &dir,
                AddonSource::UserDir(dir.clone()),
                seen_addon_ids,
                seen_theme_ids,
            );
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn load_addon_dir(
        &mut self,
        dir: &Path,
        source: AddonSource,
        seen_addon_ids: &mut HashSet<String>,
        seen_theme_ids: &mut HashSet<String>,
    ) {
        let manifest_path = dir.join("addon.toml");
        let manifest_src = match std::fs::read_to_string(&manifest_path) {
            Ok(s) => s,
            Err(e) => {
                self.diagnostics.push(Diagnostic {
                    level: DiagnosticLevel::Error,
                    source: manifest_path.display().to_string(),
                    message: format!("could not read addon.toml: {e}"),
                });
                return;
            }
        };
        let manifest = match AddonManifest::parse_toml(&manifest_src) {
            Ok(m) => m,
            Err(e) => {
                self.diagnostics.push(Diagnostic {
                    level: DiagnosticLevel::Error,
                    source: manifest_path.display().to_string(),
                    message: e,
                });
                return;
            }
        };
        if !manifest.supports_current_platform() {
            self.diagnostics.push(Diagnostic {
                level: DiagnosticLevel::Warning,
                source: manifest_path.display().to_string(),
                message: format!(
                    "addon {:?} does not target this platform; skipped",
                    manifest.id
                ),
            });
            return;
        }
        if !seen_addon_ids.insert(manifest.id.clone()) {
            self.diagnostics.push(Diagnostic {
                level: DiagnosticLevel::Warning,
                source: manifest_path.display().to_string(),
                message: format!("duplicate addon id {:?}; skipped", manifest.id),
            });
            return;
        }

        let mut theme_ids = Vec::new();
        let multi = manifest.contributes.ui_themes.len() > 1;
        for rel in &manifest.contributes.ui_themes {
            let theme_path = dir.join(rel);
            let theme_src = match std::fs::read_to_string(&theme_path) {
                Ok(s) => s,
                Err(e) => {
                    self.diagnostics.push(Diagnostic {
                        level: DiagnosticLevel::Error,
                        source: theme_path.display().to_string(),
                        message: format!("could not read UI theme: {e}"),
                    });
                    continue;
                }
            };
            let fallback_id = default_theme_id(&manifest.id, rel, multi);
            match UiTheme::parse_toml(&theme_src, &fallback_id, &manifest.name) {
                Ok((theme, warnings)) => {
                    for w in warnings {
                        self.diagnostics.push(Diagnostic {
                            level: DiagnosticLevel::Warning,
                            source: theme_path.display().to_string(),
                            message: w,
                        });
                    }
                    if !seen_theme_ids.insert(theme.id.clone()) {
                        self.diagnostics.push(Diagnostic {
                            level: DiagnosticLevel::Warning,
                            source: theme_path.display().to_string(),
                            message: format!("duplicate UI theme id {:?}; skipped", theme.id),
                        });
                        continue;
                    }
                    theme_ids.push(theme.id.clone());
                    self.ui_themes.push(RegisteredUiTheme {
                        addon_id: manifest.id.clone(),
                        addon_name: manifest.name.clone(),
                        source: source.clone(),
                        theme,
                    });
                }
                Err(e) => {
                    self.diagnostics.push(Diagnostic {
                        level: DiagnosticLevel::Error,
                        source: theme_path.display().to_string(),
                        message: e,
                    });
                }
            }
        }

        self.addons.push(LoadedAddon {
            manifest,
            source,
            ui_theme_ids: theme_ids,
        });
    }

    pub fn addons(&self) -> &[LoadedAddon] {
        &self.addons
    }

    pub fn ui_themes(&self) -> &[RegisteredUiTheme] {
        &self.ui_themes
    }

    pub fn find_ui_theme(&self, id: &str) -> Option<&RegisteredUiTheme> {
        self.ui_themes.iter().find(|t| t.theme.id == id)
    }

    pub fn default_ui_theme(&self) -> &RegisteredUiTheme {
        self.find_ui_theme(DEFAULT_UI_THEME_ID)
            .unwrap_or_else(|| &self.ui_themes[0])
    }

    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    pub fn user_dir_scanned(&self) -> bool {
        self.user_dir_scanned
    }

    pub fn addons_dir(&self) -> &Path {
        &self.addons_dir
    }
}

fn default_theme_id(addon_id: &str, rel_path: &str, multi: bool) -> String {
    if !multi {
        return addon_id.to_string();
    }
    let stem = Path::new(rel_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("theme");
    format!("{addon_id}.{stem}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builtins::{HIGH_CONTRAST_THEME_ID, STUDIO_LIGHT_THEME_ID};

    fn temp_dir(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "rustudio-addons-test-{}-{}-{tag}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn write_sample_addon(dir: &Path, id: &str, name: &str, accent: &str) {
        std::fs::create_dir_all(dir.join("themes")).unwrap();
        std::fs::write(
            dir.join("addon.toml"),
            format!(
                r#"schema = 1
id = "{id}"
name = "{name}"
version = "1.0.0"
author = "Tester"
description = "Test theme addon"

[contributes]
ui_themes = ["themes/custom.toml"]
"#
            ),
        )
        .unwrap();
        std::fs::write(
            dir.join("themes/custom.toml"),
            format!(
                r##"id = "{id}"
name = "{name}"
appearance = "dark"

[colors]
accent = "{accent}"
"##
            ),
        )
        .unwrap();
    }

    #[test]
    fn builtins_always_present() {
        let reg = AddonRegistry::discover(&DiscoveryConfig::builtins_only());
        assert!(reg.diagnostics().is_empty());
        assert!(reg.find_ui_theme(DEFAULT_UI_THEME_ID).is_some());
        assert!(reg.find_ui_theme(STUDIO_LIGHT_THEME_ID).is_some());
        assert!(reg.find_ui_theme(HIGH_CONTRAST_THEME_ID).is_some());
        assert_eq!(reg.default_ui_theme().theme.id, DEFAULT_UI_THEME_ID);
    }

    #[test]
    fn deterministic_and_non_interactive_skip_user_dir_unless_opted_in() {
        let root = temp_dir("gating");
        write_sample_addon(&root.join("my-theme"), "test.my-theme", "My Theme", "#ff5500");

        // Interactive + non-deterministic loads user dir.
        let reg = AddonRegistry::discover(&DiscoveryConfig {
            interactive: true,
            deterministic: false,
            no_addons: false,
            with_addons: false,
            extra_dirs: Vec::new(),
            user_dir: Some(root.clone()),
        });
        assert!(reg.user_dir_scanned());
        assert!(reg.find_ui_theme("test.my-theme").is_some());

        // Deterministic skips user dir.
        let reg = AddonRegistry::discover(&DiscoveryConfig {
            interactive: true,
            deterministic: true,
            no_addons: false,
            with_addons: false,
            extra_dirs: Vec::new(),
            user_dir: Some(root.clone()),
        });
        assert!(!reg.user_dir_scanned());
        assert!(reg.find_ui_theme("test.my-theme").is_none());

        // Non-interactive harness skips user dir.
        let reg = AddonRegistry::discover(&DiscoveryConfig {
            interactive: false,
            deterministic: false,
            no_addons: false,
            with_addons: false,
            extra_dirs: Vec::new(),
            user_dir: Some(root.clone()),
        });
        assert!(!reg.user_dir_scanned());
        assert!(reg.find_ui_theme("test.my-theme").is_none());

        // `--with-addons` opts in even under deterministic/non-interactive.
        let reg = AddonRegistry::discover(&DiscoveryConfig {
            interactive: false,
            deterministic: true,
            no_addons: false,
            with_addons: true,
            extra_dirs: Vec::new(),
            user_dir: Some(root.clone()),
        });
        assert!(reg.user_dir_scanned());
        assert!(reg.find_ui_theme("test.my-theme").is_some());

        // `--addon <DIR>` loads the explicit directory under deterministic/non-interactive.
        let reg = AddonRegistry::discover(&DiscoveryConfig {
            interactive: false,
            deterministic: true,
            no_addons: false,
            with_addons: false,
            extra_dirs: vec![root.join("my-theme")],
            user_dir: Some(root.clone()),
        });
        assert!(!reg.user_dir_scanned());
        let found = reg.find_ui_theme("test.my-theme").unwrap();
        assert!(matches!(found.source, AddonSource::CliDir(_)));

        // `--no-addons` disables BOTH user dir and `--addon <DIR>` (safe mode).
        let reg = AddonRegistry::discover(&DiscoveryConfig {
            interactive: true,
            deterministic: false,
            no_addons: true,
            with_addons: true,
            extra_dirs: vec![root.join("my-theme")],
            user_dir: Some(root.clone()),
        });
        assert!(!reg.user_dir_scanned());
        assert!(reg.find_ui_theme("test.my-theme").is_none());
        assert!(reg.find_ui_theme(DEFAULT_UI_THEME_ID).is_some());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn malformed_addons_produce_non_fatal_diagnostics() {
        let root = temp_dir("malformed");

        // Broken TOML manifest
        let bad_manifest = root.join("01-broken");
        std::fs::create_dir_all(&bad_manifest).unwrap();
        std::fs::write(bad_manifest.join("addon.toml"), "not valid = [ toml").unwrap();

        // Duplicate built-in id
        let dup_builtin = root.join("02-dup-builtin");
        write_sample_addon(&dup_builtin, DEFAULT_UI_THEME_ID, "Fake Dark", "#00ff00");

        // Good manifest with malformed theme file + valid sibling addon
        let bad_theme = root.join("03-bad-theme");
        std::fs::create_dir_all(bad_theme.join("themes")).unwrap();
        std::fs::write(
            bad_theme.join("addon.toml"),
            r#"schema = 1
id = "test.bad-theme"
name = "Bad Theme"
version = "1.0.0"
[contributes]
ui_themes = ["themes/broken.toml"]
"#,
        )
        .unwrap();
        std::fs::write(bad_theme.join("themes/broken.toml"), "[[[invalid").unwrap();

        let good = root.join("04-good");
        write_sample_addon(&good, "test.survivor", "Survivor", "#123456");

        let reg = AddonRegistry::discover(&DiscoveryConfig {
            interactive: true,
            deterministic: false,
            no_addons: false,
            with_addons: false,
            extra_dirs: Vec::new(),
            user_dir: Some(root.clone()),
        });

        assert!(reg.find_ui_theme("test.survivor").is_some());
        assert!(
            reg.diagnostics().len() >= 3,
            "expected diagnostics for broken manifest, dup id, and broken theme: {:?}",
            reg.diagnostics()
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn env_disables_addons_parsing() {
        assert!(!env_disables_addons(None));
        assert!(!env_disables_addons(Some("")));
        assert!(!env_disables_addons(Some("0")));
        assert!(!env_disables_addons(Some("false")));
        assert!(!env_disables_addons(Some("off")));
        assert!(env_disables_addons(Some("1")));
        assert!(env_disables_addons(Some("true")));
        assert!(env_disables_addons(Some("on")));
    }
}
