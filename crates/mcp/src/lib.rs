pub mod catalog;
pub mod client;
pub mod doctor;
pub mod error;
pub mod manifest;
pub mod paths;
pub mod registry;

pub use catalog::{Catalog, InstallKind, ServerRecipe};
pub use client::{
    ClientAdapter, RegisteredServer, ServerSpec, all_clients, client_ids, find_client,
};
pub use doctor::{CheckStatus, DoctorOptions, DoctorReport, HandshakeCheck, ServerCheck, doctor};
pub use error::{McpError, Result};
pub use manifest::{InstalledServer, McpManifest};
pub use registry::{
    AddOptions, AddReport, ClientWrite, RemoveReport, ServerStatus, StepResult, add, join_ids,
    remove, resolve_command, source_cache_dir, status_list,
};
