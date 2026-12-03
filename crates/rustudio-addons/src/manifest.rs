//! `addon.toml` manifest schema and validation.

use serde::{Deserialize, Serialize};

/// Current manifest schema version supported by this build.
pub const SCHEMA_VERSION: u32 = 1;

/// Target platform filter declared by an addon manifest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Desktop,
    Web,
}

impl Platform {
    /// Returns the platform this binary was compiled for.
    pub const fn current() -> Self {
        #[cfg(target_arch = "wasm32")]
        {
            Platform::Web
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            Platform::Desktop
        }
    }
}

fn default_platforms() -> Vec<Platform> {
    vec![Platform::Desktop, Platform::Web]
}

/// Top-level `addon.toml` manifest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddonManifest {
    pub schema: u32,
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub min_rustudio: Option<String>,
    #[serde(default = "default_platforms")]
    pub platforms: Vec<Platform>,
    #[serde(default)]
    pub contributes: Contributes,
    #[serde(default)]
    pub runtime: Option<RuntimeSpec>,
    #[serde(default)]
    pub permissions: PermissionsSpec,
}

/// Declarative (zero-code, zero-permission) contributions declared in `[contributes]`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Contributes {
    pub ui_themes: Vec<String>,
    pub script_themes: Vec<String>,
    pub icon_packs: Vec<String>,
    pub font_packs: Vec<String>,
    pub keymaps: Vec<String>,
    pub snippets: Vec<String>,
}

/// Programmable addon entrypoint declared in `[runtime]` (Phase 2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeSpec {
    pub engine: String,
    pub entry: String,
    #[serde(default)]
    pub activation_events: Vec<String>,
}

/// Capabilities declared in `[permissions]` (Phase 2).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PermissionsSpec {
    pub capabilities: Vec<String>,
    pub http_domains: Vec<String>,
    pub external_editor: bool,
}

impl AddonManifest {
    /// Parses and validates an `addon.toml` document.
    pub fn parse_toml(src: &str) -> Result<Self, String> {
        let manifest: Self = toml::from_str(src).map_err(|e| format!("invalid addon.toml: {e}"))?;
        manifest.validate()?;
        Ok(manifest)
    }

    /// Validates schema version, identifier grammar, required metadata and relative paths.
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != SCHEMA_VERSION {
            return Err(format!(
                "unsupported addon schema version {} (expected {})",
                self.schema, SCHEMA_VERSION
            ));
        }
        validate_addon_id(&self.id)?;
        if self.name.trim().is_empty() {
            return Err("addon `name` must not be empty".into());
        }
        if self.version.trim().is_empty() {
            return Err("addon `version` must not be empty".into());
        }
        if self.platforms.is_empty() {
            return Err("addon `platforms` must list at least one platform".into());
        }
        for (kind, list) in [
            ("ui_themes", &self.contributes.ui_themes),
            ("script_themes", &self.contributes.script_themes),
            ("icon_packs", &self.contributes.icon_packs),
            ("font_packs", &self.contributes.font_packs),
            ("keymaps", &self.contributes.keymaps),
            ("snippets", &self.contributes.snippets),
        ] {
            for rel in list {
                validate_relative_path(kind, rel)?;
            }
        }
        if let Some(rt) = &self.runtime {
            if rt.engine.trim().is_empty() {
                return Err("addon `runtime.engine` must not be empty".into());
            }
            validate_relative_path("runtime.entry", &rt.entry)?;
        }
        Ok(())
    }

    /// Whether this addon declares support for the platform this binary runs on.
    pub fn supports_current_platform(&self) -> bool {
        self.platforms.contains(&Platform::current())
    }
}

/// Validates reverse-DNS / slug addon identifiers (`[a-z0-9._-]`, starting with `[a-z0-9]`).
pub fn validate_addon_id(id: &str) -> Result<(), String> {
    if id.is_empty() {
        return Err("addon `id` must not be empty".into());
    }
    if id.len() > 128 {
        return Err(format!("addon `id` {id:?} exceeds 128 characters"));
    }
    let bytes = id.as_bytes();
    if !bytes[0].is_ascii_lowercase() && !bytes[0].is_ascii_digit() {
        return Err(format!(
            "addon `id` {id:?} must start with a lowercase ASCII letter or digit"
        ));
    }
    if id.contains("..") {
        return Err(format!("addon `id` {id:?} must not contain '..'"));
    }
    if !bytes
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-'))
    {
        return Err(format!(
            "addon `id` {id:?} may only contain [a-z0-9._-]"
        ));
    }
    Ok(())
}

/// Ensures contributed paths stay strictly inside the addon package.
pub fn validate_relative_path(field: &str, rel: &str) -> Result<(), String> {
    if rel.trim().is_empty() {
        return Err(format!("{field}: path must not be empty"));
    }
    if rel.contains('\0') {
        return Err(format!("{field}: path {rel:?} contains NUL byte"));
    }
    if rel.starts_with('/') || rel.starts_with('\\') {
        return Err(format!("{field}: path {rel:?} must be relative"));
    }
    // Reject Windows drive-letter prefixes like `C:\...` or `C:...`.
    if rel.as_bytes().get(1) == Some(&b':') && rel.as_bytes()[0].is_ascii_alphabetic() {
        return Err(format!("{field}: path {rel:?} must be relative"));
    }
    for segment in rel.split(['/', '\\']) {
        if segment == ".." {
            return Err(format!(
                "{field}: path {rel:?} must not contain parent traversal ('..')"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_full_manifest() {
        let src = r#"
schema = 1
id = "catppuccin.mocha"
name = "Catppuccin Mocha"
version = "1.0.0"
author = "Example"
description = "Soothing pastel theme"
min_rustudio = "0.8.0"
platforms = ["desktop", "web"]

[contributes]
ui_themes = ["themes/mocha-ui.toml"]
script_themes = ["themes/mocha-script.toml"]
icon_packs = ["icons/pack.toml"]
font_packs = ["fonts/pack.toml"]
keymaps = ["keymaps/vscode.toml"]
snippets = ["snippets/luau.json"]

[runtime]
engine = "luau"
entry = "src/init.luau"
activation_events = ["onStartup"]

[permissions]
capabilities = ["ui.panels", "storage.local"]
http_domains = ["api.example.com"]
external_editor = false
"#;
        let m = AddonManifest::parse_toml(src).expect("valid manifest");
        assert_eq!(m.id, "catppuccin.mocha");
        assert_eq!(m.contributes.ui_themes, vec!["themes/mocha-ui.toml"]);
        assert_eq!(m.contributes.snippets, vec!["snippets/luau.json"]);
        assert_eq!(m.runtime.as_ref().unwrap().engine, "luau");
        assert_eq!(m.permissions.capabilities, vec!["ui.panels", "storage.local"]);
        assert!(m.supports_current_platform());
    }

    #[test]
    fn defaults_platforms_to_desktop_and_web() {
        let src = r#"
schema = 1
id = "example.minimal"
name = "Minimal"
version = "0.1.0"
"#;
        let m = AddonManifest::parse_toml(src).unwrap();
        assert_eq!(m.platforms, vec![Platform::Desktop, Platform::Web]);
    }

    #[test]
    fn rejects_bad_schema_id_and_traversal() {
        assert!(AddonManifest::parse_toml(
            r#"schema = 2
id = "ok.id"
name = "X"
version = "1.0.0""#
        )
        .is_err());

        assert!(AddonManifest::parse_toml(
            r#"schema = 1
id = "BadCaps"
name = "X"
version = "1.0.0""#
        )
        .is_err());

        assert!(AddonManifest::parse_toml(
            r#"schema = 1
id = "ok.id"
name = "X"
version = "1.0.0"
[contributes]
ui_themes = ["../escape.toml"]"#
        )
        .is_err());

        assert!(AddonManifest::parse_toml(
            r#"schema = 1
id = "ok.id"
name = "X"
version = "1.0.0"
[contributes]
ui_themes = ["/etc/passwd"]"#
        )
        .is_err());
    }
}
