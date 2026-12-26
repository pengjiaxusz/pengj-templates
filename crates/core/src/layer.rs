use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct LayerMeta {
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub depends: Vec<String>,
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default)]
    pub update_ignore: Vec<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct LayerInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub depends: Vec<String>,
    pub skills: Vec<String>,
    pub file_count: usize,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct SkillInfo {
    pub name: String,
    pub description: String,
}

pub const LAYER_META_FILE: &str = "layer.toml";
