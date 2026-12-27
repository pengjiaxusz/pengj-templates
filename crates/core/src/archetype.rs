use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};

const BASE_LAYERS: &[&str] = &["common", "just", "gate", "ci", "agent", "vscode"];
const RUST_DEFAULT_LAYERS: &[&str] = &["worktree", "bque"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Archetype {
    RustCli,
    RustLibWorkspace,
    RustDesktopApp,
}

impl Archetype {
    pub const ALL: &'static [Self] = &[Self::RustCli, Self::RustLibWorkspace, Self::RustDesktopApp];

    pub const fn id(self) -> &'static str {
        match self {
            Self::RustCli => "rust-cli",
            Self::RustLibWorkspace => "rust-lib-workspace",
            Self::RustDesktopApp => "rust-desktop-app",
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::RustCli => "Rust 命令行工具",
            Self::RustLibWorkspace => "Rust 多 Crate 库工作区",
            Self::RustDesktopApp => "Rust 重型桌面应用",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::RustCli => {
                "单仓 Rust 命令行工具：默认装配多工作树共享编译目录、全局编译排队与对应可见性轨道的自动发版链路"
            }
            Self::RustLibWorkspace => {
                "多 Crate Rust 库工作区：默认装配工作区基线、依赖特性统一、多工作树共享编译目录、全局编译排队与轻量库发版轨道"
            }
            Self::RustDesktopApp => {
                "重型 Rust 桌面应用：默认装配工作区四档桌面编译配置、GPU/无头测试骨架、视觉交付与增量发布层（特定 UI 框架按需显式叠加）"
            }
        }
    }

    pub fn parse(raw: &str) -> Result<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "rust-cli" => Ok(Self::RustCli),
            "rust-lib-workspace" => Ok(Self::RustLibWorkspace),
            "rust-desktop-app" => Ok(Self::RustDesktopApp),
            _ => Err(CoreError::UnknownArchetype(raw.trim().to_string())),
        }
    }

    pub fn layers(self, visibility: Visibility) -> Vec<String> {
        let mut out: Vec<String> = BASE_LAYERS
            .iter()
            .chain(RUST_DEFAULT_LAYERS.iter())
            .map(|s| (*s).to_string())
            .collect();
        match self {
            Self::RustCli => {
                out.push("rust".to_string());
                match visibility {
                    Visibility::Public => {
                        out.push("rust-ci".to_string());
                        out.push("release".to_string());
                        out.push("auto-release".to_string());
                    }
                    Visibility::Private => {
                        out.push("ci-worker".to_string());
                        out.push("auto-release".to_string());
                    }
                }
            }
            Self::RustLibWorkspace => {
                out.push("rust-workspace".to_string());
                match visibility {
                    Visibility::Public => {
                        out.push("rust-ci".to_string());
                        out.push("release".to_string());
                        out.push("auto-release".to_string());
                    }
                    Visibility::Private => {
                        out.push("ci-worker".to_string());
                        out.push("auto-release".to_string());
                    }
                }
            }
            Self::RustDesktopApp => {
                out.push("rust-workspace".to_string());
                out.push("visual-delivery".to_string());
                out.push("delta-release".to_string());
                match visibility {
                    Visibility::Public => {
                        out.push("rust-ci".to_string());
                        out.push("release".to_string());
                        out.push("auto-release".to_string());
                    }
                    Visibility::Private => {
                        out.push("ci-worker".to_string());
                        out.push("auto-release".to_string());
                    }
                }
            }
        }
        out
    }

    pub fn default_options(self, visibility: Visibility) -> BTreeMap<String, serde_json::Value> {
        let mut opts = BTreeMap::new();
        let is_desktop = matches!(self, Self::RustDesktopApp);
        opts.insert(
            "desktop_app".to_string(),
            serde_json::Value::Bool(is_desktop),
        );
        if matches!(visibility, Visibility::Public) {
            let release_mode = match self {
                Self::RustCli => "cli",
                Self::RustLibWorkspace => "library",
                Self::RustDesktopApp => "desktop",
            };
            opts.insert(
                "release_mode".to_string(),
                serde_json::Value::String(release_mode.to_string()),
            );
        }
        opts
    }

    pub fn info(self) -> ArchetypeInfo {
        ArchetypeInfo {
            id: self.id().to_string(),
            name: self.name().to_string(),
            description: self.description().to_string(),
            public_layers: self.layers(Visibility::Public),
            private_layers: self.layers(Visibility::Private),
            public_options: self.default_options(Visibility::Public),
            private_options: self.default_options(Visibility::Private),
        }
    }
}

impl FromStr for Archetype {
    type Err = CoreError;

    fn from_str(s: &str) -> Result<Self> {
        Self::parse(s)
    }
}

impl fmt::Display for Archetype {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.id())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Visibility {
    Public,
    Private,
}

impl Visibility {
    pub const ALL: &'static [Self] = &[Self::Public, Self::Private];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Private => "private",
        }
    }

    pub fn parse(raw: &str) -> Result<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "public" => Ok(Self::Public),
            "private" => Ok(Self::Private),
            _ => Err(CoreError::UnknownVisibility(raw.trim().to_string())),
        }
    }
}

impl FromStr for Visibility {
    type Err = CoreError;

    fn from_str(s: &str) -> Result<Self> {
        Self::parse(s)
    }
}

impl fmt::Display for Visibility {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.id())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ArchetypeInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub public_layers: Vec<String>,
    pub private_layers: Vec<String>,
    pub public_options: BTreeMap<String, serde_json::Value>,
    pub private_options: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ArchetypePlan {
    pub archetype: Archetype,
    pub visibility: Visibility,
    pub layers: Vec<String>,
    pub options: BTreeMap<String, serde_json::Value>,
}

pub fn list_archetypes() -> Vec<ArchetypeInfo> {
    Archetype::ALL.iter().map(|a| a.info()).collect()
}

pub fn expand_archetype(
    archetype: Archetype,
    visibility: Visibility,
    extra_layers: &[String],
    mut options: BTreeMap<String, serde_json::Value>,
) -> ArchetypePlan {
    let mut layers = Vec::new();
    let mut seen = BTreeSet::new();
    for layer in archetype.layers(visibility) {
        if seen.insert(layer.clone()) {
            layers.push(layer);
        }
    }
    for raw in extra_layers {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let owned = trimmed.to_string();
        if seen.insert(owned.clone()) {
            layers.push(owned);
        }
    }
    for (k, v) in archetype.default_options(visibility) {
        options.entry(k).or_insert(v);
    }
    ArchetypePlan {
        archetype,
        visibility,
        layers,
        options,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_archetype_and_visibility_reject_unknown_values() {
        assert_eq!(Archetype::parse("rust-cli").unwrap(), Archetype::RustCli);
        assert_eq!(
            Archetype::parse(" RUST-LIB-WORKSPACE ").unwrap(),
            Archetype::RustLibWorkspace
        );
        assert_eq!(
            Archetype::parse("rust-desktop-app").unwrap(),
            Archetype::RustDesktopApp
        );
        assert!(matches!(
            Archetype::parse("unknown"),
            Err(CoreError::UnknownArchetype(_))
        ));

        assert_eq!(Visibility::parse("public").unwrap(), Visibility::Public);
        assert_eq!(Visibility::parse(" PRIVATE ").unwrap(), Visibility::Private);
        assert!(matches!(
            Visibility::parse("internal"),
            Err(CoreError::UnknownVisibility(_))
        ));
    }

    #[test]
    fn all_rust_archetypes_include_worktree_and_bque_and_keep_unbound_ui_opt_in() {
        for archetype in Archetype::ALL {
            for visibility in Visibility::ALL {
                let layers = archetype.layers(*visibility);
                assert!(layers.iter().any(|l| l == "worktree"));
                assert!(layers.iter().any(|l| l == "bque"));
                assert!(
                    layers.iter().any(|l| l == "auto-release"),
                    "{archetype}/{visibility} 应默认包含 auto-release 层"
                );
                assert!(
                    !layers.iter().any(|l| l == "unbound-ui"),
                    "{archetype}/{visibility} 不应硬绑定 unbound-ui"
                );
            }
        }
        let desktop_public = Archetype::RustDesktopApp.layers(Visibility::Public);
        assert!(desktop_public.iter().any(|l| l == "visual-delivery"));
        assert!(desktop_public.iter().any(|l| l == "delta-release"));
        assert!(desktop_public.iter().any(|l| l == "release"));
        assert!(desktop_public.iter().any(|l| l == "rust-ci"));
        assert!(desktop_public.iter().any(|l| l == "auto-release"));
        assert!(!desktop_public.iter().any(|l| l == "ci-worker"));

        let desktop_private = Archetype::RustDesktopApp.layers(Visibility::Private);
        assert!(desktop_private.iter().any(|l| l == "visual-delivery"));
        assert!(desktop_private.iter().any(|l| l == "delta-release"));
        assert!(desktop_private.iter().any(|l| l == "ci-worker"));
        assert!(desktop_private.iter().any(|l| l == "auto-release"));
        assert!(!desktop_private.iter().any(|l| l == "release"));
        assert!(!desktop_private.iter().any(|l| l == "rust-ci"));
    }

    #[test]
    fn expand_archetype_deduplicates_layers_and_preserves_caller_option_overrides() {
        let mut caller_opts = BTreeMap::new();
        caller_opts.insert("release_mode".to_string(), serde_json::json!("cli"));
        let plan = expand_archetype(
            Archetype::RustDesktopApp,
            Visibility::Public,
            &[
                "unbound-ui".to_string(),
                "worktree".to_string(),
                "  ".to_string(),
                "subrepo".to_string(),
            ],
            caller_opts,
        );
        assert_eq!(plan.layers.iter().filter(|l| *l == "worktree").count(), 1);
        assert!(plan.layers.iter().any(|l| l == "unbound-ui"));
        assert!(plan.layers.iter().any(|l| l == "subrepo"));
        assert_eq!(
            plan.options.get("desktop_app").and_then(|v| v.as_bool()),
            Some(true)
        );
        assert_eq!(
            plan.options.get("release_mode").and_then(|v| v.as_str()),
            Some("cli")
        );
    }
}
