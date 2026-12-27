use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("未知的层: {0}")]
    UnknownLayer(String),

    #[error("未知的项目原型: {0}（可选 rust-cli / rust-lib-workspace / rust-desktop-app）")]
    UnknownArchetype(String),

    #[error("未知的可见性轨道: {0}（可选 public / private）")]
    UnknownVisibility(String),

    #[error("增量加层时需要至少指定一个层")]
    EmptyLayerSelection,

    #[error("层存在循环依赖: {0:?}")]
    CircularDependency(Vec<String>),

    #[error("项目名无效: {0}")]
    InvalidProjectName(String),

    #[error("目标目录已存在且非空: {0}")]
    DirExists(String),

    #[error(
        "未找到 .pengj-templates/manifest.json manifest，目录可能不是由 pengj-templates 生成，或仍是旧版布局（清单在根 .pengj-templates.json、门禁配置在根 .gate.toml、自检脚本在根 scripts/、配方模块在根 just/）：把这些搬进 .pengj-templates/ 后重跑: {0}"
    )]
    MissingManifest(String),

    #[error("模板渲染失败: {0}")]
    Render(String),

    #[error("模板目录不存在: {0}")]
    TemplateRoot(String),

    #[error(
        "模板根 {0} 下没有任何含 layer.toml 的层目录——--templates 要指向直接含各层目录（common/just/rust ...）的 templates/，而不是仓库根"
    )]
    EmptyTemplateRoot(String),

    #[error(
        "项目清单记录的层在模板根里一个都不存在（请求: {requested}；可用: {available}）——模板根可能指到了别的仓库的 templates/；已拒绝按「层全被移除」执行，否则会把所有受管文件当上游删除清空"
    )]
    LayerSetUnresolved {
        requested: String,
        available: String,
    },

    #[error("IO 错误: {0}")]
    Io(#[from] std::io::Error),

    #[error("TOML 解析错误: {0}")]
    Toml(#[from] toml::de::Error),

    #[error("JSON 解析错误: {0}")]
    Json(#[from] serde_json::Error),

    #[error("子仓库登记表无效: {0}")]
    SubrepoRegistry(String),

    #[error("迁移水位线配置无效: {0}")]
    MigrationWatermark(String),

    #[error("测试分区配置或执行失败: {0}")]
    TestPartitions(String),

    #[error("git 命令失败: {0}")]
    Git(String),

    #[error("定时清扫配置或调度失败: {0}")]
    TargetSchedule(String),
}

pub type Result<T> = std::result::Result<T, CoreError>;
