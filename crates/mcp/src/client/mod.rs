use std::path::PathBuf;

use crate::error::Result;

pub mod json_file;

pub use json_file::{JsonFileClient, Layout};

#[derive(Debug, Clone)]
pub struct ServerSpec {
    pub name: String,
    pub command: Option<String>,
    pub args: Vec<String>,
    pub env: std::collections::BTreeMap<String, String>,
    pub url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct RegisteredServer {
    pub name: String,
    pub command: Option<String>,
    pub args: Vec<String>,
    pub url: Option<String>,
    pub enabled: bool,
}

pub trait ClientAdapter {
    fn id(&self) -> &'static str;
    fn label(&self) -> &'static str;
    fn config_path(&self) -> Result<PathBuf>;
    fn list(&self) -> Result<Vec<RegisteredServer>>;
    fn render(&self, spec: &ServerSpec) -> Result<serde_json::Value>;
    fn upsert(&self, spec: &ServerSpec) -> Result<bool>;
    fn remove(&self, name: &str) -> Result<bool>;
    fn post_steps(&self) -> Vec<String>;
}

pub fn all_clients() -> Vec<Box<dyn ClientAdapter>> {
    vec![
        Box::new(JsonFileClient::workbuddy()),
        Box::new(JsonFileClient::opencode()),
        Box::new(JsonFileClient::claude_code()),
        Box::new(JsonFileClient::antigravity()),
        Box::new(JsonFileClient::trae()),
    ]
}

pub fn find_client(id: &str) -> Result<Box<dyn ClientAdapter>> {
    all_clients()
        .into_iter()
        .find(|c| c.id() == id)
        .ok_or_else(|| {
            let all: Vec<&str> = all_clients().iter().map(|c| c.id()).collect();
            crate::error::McpError::UnknownClient(id.to_string(), all.join(", "))
        })
}

pub fn client_ids() -> Vec<&'static str> {
    all_clients().iter().map(|c| c.id()).collect()
}
