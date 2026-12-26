use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::paths;

pub const MANIFEST_FILE: &str = "manifest.json";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct McpManifest {
    #[serde(default)]
    pub tool: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub servers: BTreeMap<String, InstalledServer>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledServer {
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub clients: Vec<String>,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub installed_at: u64,
}

impl McpManifest {
    pub fn path() -> Result<PathBuf> {
        Ok(paths::config_dir()?.join(MANIFEST_FILE))
    }

    pub fn load() -> Result<Self> {
        let path = Self::path()?;
        if !path.exists() {
            return Ok(Self {
                tool: "pengj-mcp".into(),
                version: env!("CARGO_PKG_VERSION").into(),
                servers: BTreeMap::new(),
            });
        }
        let text = std::fs::read_to_string(&path)?;
        if text.trim().is_empty() {
            return Ok(Self::default());
        }
        Ok(serde_json::from_str(&text)?)
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::path()?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut text = serde_json::to_string_pretty(self)?;
        text.push('\n');
        std::fs::write(path, text)?;
        Ok(())
    }

    pub fn record(&mut self, server: InstalledServer) {
        self.tool = "pengj-mcp".into();
        self.version = env!("CARGO_PKG_VERSION").into();
        match self.servers.get_mut(&server.name) {
            Some(existing) => {
                for c in &server.clients {
                    if !existing.clients.contains(c) {
                        existing.clients.push(c.clone());
                    }
                }
                existing.command = server.command;
                existing.args = server.args;
                existing.source = server.source;
                existing.installed_at = server.installed_at;
            }
            None => {
                self.servers.insert(server.name.clone(), server);
            }
        }
    }

    pub fn forget_client(&mut self, name: &str, client: &str) {
        if let Some(entry) = self.servers.get_mut(name) {
            entry.clients.retain(|c| c != client);
            if entry.clients.is_empty() {
                self.servers.remove(name);
            }
        }
    }

    pub fn forget(&mut self, name: &str) {
        self.servers.remove(name);
    }
}

pub fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
