//! Bundled built-in addons embedded directly into the binary (Desktop & Web).

pub const DEFAULT_UI_THEME_ID: &str = "rustudio.studio-dark";
pub const STUDIO_LIGHT_THEME_ID: &str = "rustudio.studio-light";
pub const HIGH_CONTRAST_THEME_ID: &str = "rustudio.high-contrast";

/// One embedded built-in addon package.
pub struct BuiltinAddon {
    pub manifest_toml: &'static str,
    pub files: &'static [(&'static str, &'static str)],
}

pub const BUILTIN_ADDONS: &[BuiltinAddon] = &[
    BuiltinAddon {
        manifest_toml: include_str!("../builtins/studio-dark/addon.toml"),
        files: &[(
            "themes/studio-dark.toml",
            include_str!("../builtins/studio-dark/themes/studio-dark.toml"),
        )],
    },
    BuiltinAddon {
        manifest_toml: include_str!("../builtins/studio-light/addon.toml"),
        files: &[(
            "themes/studio-light.toml",
            include_str!("../builtins/studio-light/themes/studio-light.toml"),
        )],
    },
    BuiltinAddon {
        manifest_toml: include_str!("../builtins/high-contrast/addon.toml"),
        files: &[(
            "themes/high-contrast.toml",
            include_str!("../builtins/high-contrast/themes/high-contrast.toml"),
        )],
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AddonManifest, UiTheme};

    #[test]
    fn all_builtins_parse_cleanly_without_warnings() {
        for b in BUILTIN_ADDONS {
            let manifest = AddonManifest::parse_toml(b.manifest_toml)
                .expect("built-in addon.toml must be valid");
            assert!(!manifest.contributes.ui_themes.is_empty());
            for rel in &manifest.contributes.ui_themes {
                let src = b
                    .files
                    .iter()
                    .find(|(p, _)| p == rel)
                    .map(|(_, s)| *s)
                    .expect("contributed built-in theme file must exist");
                let (theme, warnings) =
                    UiTheme::parse_toml(src, &manifest.id, &manifest.name).unwrap();
                assert!(
                    warnings.is_empty(),
                    "built-in {} had warnings: {warnings:?}",
                    manifest.id
                );
                assert_eq!(theme.id, manifest.id);
            }
        }
    }

    #[test]
    fn builtin_studio_dark_matches_base_dark_exactly() {
        let dark_file = BUILTIN_ADDONS[0].files[0].1;
        let (theme, warnings) =
            UiTheme::parse_toml(dark_file, DEFAULT_UI_THEME_ID, "Studio Dark").unwrap();
        assert!(warnings.is_empty());
        assert_eq!(theme, UiTheme::base_dark());
    }
}
