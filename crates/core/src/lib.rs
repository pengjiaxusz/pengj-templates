pub mod archetype;
pub mod block;
pub mod cargo_baseline;
pub mod ci_worker;
pub mod context;
pub mod doctor;
pub mod engine;
pub mod error;
pub mod i18n_audit;
pub mod layer;
pub mod manifest;
pub mod migration_watermark;
pub mod migrations;
pub mod render;
pub mod repo;
pub mod setup;
pub(crate) mod setup_ephemeral;
pub(crate) mod setup_tools;
pub mod subrepo;
pub mod subrepo_check;
pub mod target_prune;
pub mod target_schedule;
pub mod test_partitions;
pub(crate) mod toml_merge;
pub mod worktree;
pub mod worktree_create;

pub use archetype::{
    Archetype, ArchetypeInfo, ArchetypePlan, Visibility, expand_archetype, list_archetypes,
};
pub use cargo_baseline::{
    CargoBaselineDrift, CargoBaselineDriftKind, CargoBaselineFixResult, CargoBaselineReport,
    CargoBaselineValue, apply_cargo_baseline_fix, inspect_cargo_baseline, inspect_cargo_toml_str,
    patch_cargo_toml_str,
};
pub use ci_worker::{
    CI_WORKER_REL, CiWorkerConfig, CiWorkerExtraCache, CiWorkerGate, CiWorkerJob,
    validate_ci_worker_config, validate_ci_worker_file,
};
pub use doctor::{
    DoctorDetail, DoctorItem, DoctorLevel, DoctorOptions, DoctorReport, format_doctor_report,
    run_doctor,
};
pub use engine::{
    AddLayersReport, AdoptReport, AuditFileStatus, AuditItem, AuditReport, ConflictInfo,
    GenerateReport, UpdateOptions, UpdateReport,
};
pub use engine::{
    Templates, add_layers_to_project, adopt_project, adopt_project_with_archetype, audit_project,
    default_templates_dir, generate, generate_with_archetype, list_workspace_files,
    platform_data_dir, sync_workspace_file, update_project, update_project_with_options,
};
pub use error::{CoreError, Result};
pub use i18n_audit::{
    Finding, FindingKind, Lang, LangAudit, audit_generated, audit_project_lang, contains_han,
    format_findings,
};
pub use layer::{LayerInfo, SkillInfo};
pub use manifest::{MANIFEST_FILE, ProjectManifest};
pub use migration_watermark::{
    MIGRATION_WATERMARK_REL, MigrationCheckItem, MigrationCheckReport, MigrationWatermarkRegistry,
    UpstreamEntry, UpstreamKind, check_migration_watermarks, check_migration_watermarks_with_lang,
    refs_match,
};
pub use migrations::{MIGRATIONS, MigrationNote, notes_between};
pub use repo::{LinkSpec, RepoItem, RepoReport, RepoStatus, default_links, repo_init, repo_status};
pub use setup::{
    CommandOutput, CommandSpec, DiskSpace, EPHEMERAL_AVAIL_THRESHOLD_BYTES,
    EPHEMERAL_TOTAL_THRESHOLD_BYTES, FakeSetupEnv, MemoryInfo, NO_BUILD_AVAIL_MEM_THRESHOLD_BYTES,
    NO_BUILD_TOTAL_MEM_THRESHOLD_BYTES, SetupEnv, SetupOptions, SetupOs, SetupReport, SetupStatus,
    SetupStep, SystemSetupEnv, format_setup_report, run_setup, run_setup_with_env,
};
pub use subrepo::{DependencyMode, SUBREPO_REGISTRY_REL, SubrepoEntry, SubrepoRegistry};
pub use subrepo_check::{
    CheckItem, CheckLevel, CheckReport, check_project, check_project_with_lang, sync_exposed_skills,
};
pub use target_prune::{
    PruneOutcome, PruneTrigger, TargetHealthSnapshot, TargetPruneOptions, TargetPruneReport,
    TargetSweepReport, discover_sweep_targets, disk_pressure_threshold, format_bytes,
    format_prune_auto_line, format_prune_report, format_sweep_auto_line, format_sweep_report,
    inspect_target_health, is_disk_under_pressure, parse_size_bytes, prune_target,
    prune_target_dir, prune_target_with_context, resolve_target_dir, sweep_targets,
};
pub use target_schedule::{
    DEFAULT_SCHEDULE_INTERVAL_HOURS, SCHEDULE_TASK_NAME, SYSTEMD_UNIT_NAME, TargetScheduleOptions,
    TargetScheduleStatus, format_schedule_status, install_target_schedule,
    query_target_schedule_status, remove_target_schedule,
};
pub use test_partitions::{
    GhaMatrix, GhaMatrixEntry, ModuleFilterRule, PartitionPlan, PlanMode, RunPartitionOptions,
    TEST_PARTITIONS_REL, TestPartition, TestPartitionsConfig, TestProbe, WorkspaceCrate,
    build_clippy_affected_command, build_gha_matrix, build_modified_tests_command,
    build_partition_commands, compute_plan_from_files, default_full_run_paths, detect_default_base,
    discover_workspace, plan_partitions, plan_partitions_from_changed_files_file,
    prune_partition_to_affected, resolve_partitions, run_clippy_affected, run_modified_tests,
    run_partition,
};
pub use worktree::{
    SharedTarget, SharedTargetState, TARGET_DIR_NAME, check_shared_target, conflicting_override,
    ensure_shared_target, main_worktree, shared_target_dir,
};
pub use worktree_create::{WorktreeReport, create_worktree, worktree_dir_name};
