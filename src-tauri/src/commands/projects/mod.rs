//! Tauri commands for projects and linked workspaces, grouped by concern.

mod agents;
mod agents_model;
mod center_sync;
mod crud;
mod deploy_mode;
mod fs_safety;
mod git;
mod planning;
mod query;
pub use planning::*;
mod skill_state;
#[cfg(test)]
mod test_fixtures;
mod types;

pub use agents::*;
pub(crate) use agents_model::{
    agent_skill_configs, agent_skill_groups, available_agent_keys, is_copy_project,
};
pub use center_sync::*;
pub use crud::*;
pub use deploy_mode::*;
pub(crate) use fs_safety::{ensure_dir_within_root, ensure_safe_skill_relative_path};
pub use git::*;
pub use query::*;
pub use skill_state::*;
pub use types::*;
