//! pengj-templates 引擎
//!
//! 分层模板：模板按「层」组织（templates/<layer>/），生成时按依赖顺序合并渲染，
//! 并在目标项目写入 `.pengj-templates/manifest.json` manifest，供后续 `update` 同步模板变更。

pub mod block;
pub mod ci_worker;
pub mod context;
pub mod doctor;
pub mod engine;
pub mod error;
pub mod i18n_audit;
pub mod layer;
pub mod manifest;
pub mod migrations;
pub mod render;
pub mod repo;
pub mod setup;
pub(crate) mod setup_ephemeral;
pub(crate) mod setup_tools;
pub mod subrepo;
pub mod subrepo_check;
pub mod target_prune;
pub mod test_partitions;
pub(crate) mod toml_merge;
pub mod worktree;
pub mod worktree_create;

pub use ci_worker::{
    validate_ci_worker_config, validate_ci_worker_file, CiWorkerConfig, CiWorkerExtraCache,
    CiWorkerGate, CiWorkerJob, CI_WORKER_REL,
};
pub use doctor::{
    format_doctor_report, run_doctor, DoctorDetail, DoctorItem, DoctorLevel, DoctorOptions,
    DoctorReport,
};
pub use engine::{
    add_layers_to_project, adopt_project, audit_project, default_templates_dir, generate,
    list_workspace_files, platform_data_dir, sync_workspace_file, update_project,
    update_project_with_options, Templates,
};
pub use engine::{
    AddLayersReport, AdoptReport, AuditFileStatus, AuditItem, AuditReport, ConflictInfo,
    GenerateReport, UpdateOptions, UpdateReport,
};
pub use error::{CoreError, Result};
pub use i18n_audit::{
    audit_generated, audit_project_lang, contains_han, format_findings, Finding, FindingKind, Lang,
    LangAudit,
};
pub use layer::{LayerInfo, SkillInfo};
pub use manifest::{ProjectManifest, MANIFEST_FILE};
pub use migrations::{notes_between, MigrationNote, MIGRATIONS};
pub use repo::{default_links, repo_init, repo_status, LinkSpec, RepoItem, RepoReport, RepoStatus};
pub use setup::{
    format_setup_report, run_setup, run_setup_with_env, CommandOutput, CommandSpec, DiskSpace,
    FakeSetupEnv, MemoryInfo, SetupEnv, SetupOptions, SetupOs, SetupReport, SetupStatus, SetupStep,
    SystemSetupEnv, EPHEMERAL_AVAIL_THRESHOLD_BYTES, EPHEMERAL_TOTAL_THRESHOLD_BYTES,
    NO_BUILD_AVAIL_MEM_THRESHOLD_BYTES, NO_BUILD_TOTAL_MEM_THRESHOLD_BYTES,
};
pub use subrepo::{DependencyMode, SubrepoEntry, SubrepoRegistry, SUBREPO_REGISTRY_REL};
pub use subrepo_check::{
    check_project, check_project_with_lang, CheckItem, CheckLevel, CheckReport,
};
pub use target_prune::{
    disk_pressure_threshold, format_bytes, format_prune_auto_line, format_prune_report,
    inspect_target_health, is_disk_under_pressure, parse_size_bytes, prune_target,
    prune_target_with_context, resolve_target_dir, PruneOutcome, PruneTrigger,
    TargetHealthSnapshot, TargetPruneOptions, TargetPruneReport,
};
pub use test_partitions::{
    build_gha_matrix, build_partition_commands, compute_plan_from_files, default_full_run_paths,
    detect_default_base, discover_workspace, plan_partitions, resolve_partitions, run_partition,
    GhaMatrix, GhaMatrixEntry, PartitionPlan, PlanMode, RunPartitionOptions, TestPartition,
    TestPartitionsConfig, TestProbe, WorkspaceCrate, TEST_PARTITIONS_REL,
};
pub use worktree::{
    check_shared_target, conflicting_override, ensure_shared_target, main_worktree,
    shared_target_dir, SharedTarget, SharedTargetState, TARGET_DIR_NAME,
};
pub use worktree_create::{create_worktree, worktree_dir_name, WorktreeReport};
