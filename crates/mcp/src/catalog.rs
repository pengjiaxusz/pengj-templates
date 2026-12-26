use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{McpError, Result};

const BUILTIN: &[(&str, &str)] = &[("renderdoc", include_str!("../catalog/renderdoc.toml"))];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum InstallKind {
    #[default]
    None,
    UvGit,
    Uvx,
    Npm,
    Remote,
}

impl std::fmt::Display for InstallKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            InstallKind::None => "none",
            InstallKind::UvGit => "uv-git",
            InstallKind::Uvx => "uvx",
            InstallKind::Npm => "npm",
            InstallKind::Remote => "remote",
        };
        f.write_str(name)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct InstallSpec {
    #[serde(default)]
    pub kind: InstallKind,
    #[serde(default)]
    pub package: Option<String>,
    #[serde(default)]
    pub entry: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunSpec {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub url: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Requires {
    #[serde(default)]
    pub apps: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ClientScope {
    #[serde(default)]
    pub only: Vec<String>,
    #[serde(default)]
    pub skip: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SideSpec {
    pub what: String,
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub hint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnableSpec {
    pub what: String,
    pub file: String,
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerRecipe {
    pub name: String,
    pub summary: String,
    #[serde(default)]
    pub install: InstallSpec,
    pub run: RunSpec,
    #[serde(default)]
    pub requires: Requires,
    #[serde(default)]
    pub clients: ClientScope,
    #[serde(default)]
    pub side: Vec<SideSpec>,
    #[serde(default)]
    pub enable: Vec<EnableSpec>,
    #[serde(default)]
    pub manual_steps: Vec<String>,
}

impl ServerRecipe {
    fn validate(&self) -> Result<()> {
        if self.name.trim().is_empty() {
            return Err(McpError::InvalidCatalog("name 不能为空".into()));
        }
        if self.run.command.trim().is_empty() {
            return Err(McpError::InvalidCatalog(format!(
                "{}: run.command 不能为空",
                self.name
            )));
        }
        if self.install.kind == InstallKind::Remote && self.run.url.is_none() {
            return Err(McpError::InvalidCatalog(format!(
                "{}: kind = remote 时必须提供 run.url",
                self.name
            )));
        }
        if self.install.kind == InstallKind::UvGit
            && (self.install.package.is_none() || self.install.entry.is_none())
        {
            return Err(McpError::InvalidCatalog(format!(
                "{}: kind = uv-git 时必须提供 package 与 entry",
                self.name
            )));
        }
        Ok(())
    }

    pub fn targets(&self, client_id: &str) -> bool {
        if self.clients.only.is_empty() {
            !self.clients.skip.iter().any(|c| c == client_id)
        } else {
            self.clients.only.iter().any(|c| c == client_id)
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Catalog {
    servers: Vec<ServerRecipe>,
}

impl Catalog {
    pub fn load(extra_dir: Option<&Path>) -> Result<Self> {
        let mut servers: Vec<ServerRecipe> = Vec::new();

        for (name, text) in BUILTIN {
            let recipe: ServerRecipe = toml::from_str(text)
                .map_err(|e| McpError::InvalidCatalog(format!("内置配方 {name}: {e}")))?;
            recipe.validate()?;
            servers.push(recipe);
        }

        if let Some(dir) = extra_dir
            && dir.is_dir()
        {
            let mut files: Vec<_> = std::fs::read_dir(dir)?
                .filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|ext| ext == "toml"))
                .collect();
            files.sort();
            for file in files {
                let text = std::fs::read_to_string(&file)?;
                let recipe: ServerRecipe = toml::from_str(&text)
                    .map_err(|e| McpError::InvalidCatalog(format!("{}: {e}", file.display())))?;
                recipe.validate()?;
                servers.retain(|s| s.name != recipe.name);
                servers.push(recipe);
            }
        }

        servers.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(Self { servers })
    }

    pub fn servers(&self) -> &[ServerRecipe] {
        &self.servers
    }

    pub fn get(&self, name: &str) -> Option<&ServerRecipe> {
        self.servers.iter().find(|s| s.name == name)
    }

    pub fn require(&self, name: &str) -> Result<&ServerRecipe> {
        self.get(name).ok_or_else(|| {
            let all: Vec<&str> = self.servers.iter().map(|s| s.name.as_str()).collect();
            McpError::UnknownServer(format!("{name}（可用: {}）", all.join(", ")))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 内置配方可加载且字段完整() {
        let catalog = Catalog::load(None).expect("内置配方应能解析");
        let renderdoc = catalog.get("renderdoc").expect("应有 renderdoc 配方");
        assert_eq!(renderdoc.install.kind, InstallKind::UvGit);
        assert_eq!(renderdoc.run.command, "renderdoc-mcp");
        assert_eq!(
            renderdoc.install.package.as_deref(),
            Some("git+https://github.com/halby24/RenderDocMCP")
        );
        assert!(
            !renderdoc.side.is_empty(),
            "应声明 RenderDoc 扩展作为附属产物"
        );
        assert!(!renderdoc.manual_steps.is_empty(), "应声明人工步骤");
    }

    #[test]
    fn 外部配方按同名覆盖() {
        let dir = std::env::temp_dir().join(format!("pengj-mcp-cat-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("renderdoc.toml"),
            r#"
name = "renderdoc"
summary = "覆盖版"
[install]
kind = "none"
[run]
command = "custom-renderdoc"
"#,
        )
        .unwrap();

        let catalog = Catalog::load(Some(&dir)).unwrap();
        let r = catalog.get("renderdoc").unwrap();
        assert_eq!(r.summary, "覆盖版");
        assert_eq!(r.run.command, "custom-renderdoc");
        assert_eq!(
            catalog
                .servers()
                .iter()
                .filter(|s| s.name == "renderdoc")
                .count(),
            1,
            "同名配方不应重复"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn 缺字段的配方报错() {
        let bad = r#"
name = "x"
summary = "y"
[install]
kind = "uv-git"
[run]
command = "x"
"#;
        let recipe: ServerRecipe = toml::from_str(bad).unwrap();
        assert!(recipe.validate().is_err());
    }

    #[test]
    fn 客户端范围过滤生效() {
        let recipe: ServerRecipe = toml::from_str(
            r#"
name = "x"
summary = "y"
[run]
command = "x"
[clients]
skip = ["trae"]
"#,
        )
        .unwrap();
        assert!(recipe.targets("workbuddy"));
        assert!(!recipe.targets("trae"));
    }
}
