//! Plan project CLI operations against the same project scanner and store as the app.
use super::agents_model::{
    agent_skill_configs, linked_workspace_agent_key, project_agent_targets_for_record,
    read_workspace_skills, vendored_variant,
};
use super::fs_safety::{
    ensure_dir_within_root, ensure_safe_skill_relative_path, remove_workspace_skill_target,
};
use crate::core::{
    audit_log::AuditDraft,
    error::{AppError, TargetConflictDetail},
    installer, project_scanner,
    project_skill_match::{
        classify_sync_status, find_best_center_match, source_ref_matches_skill_path,
    },
    repo_lock::RepoLock,
    skill_store::{ProjectRecord, SkillRecord, SkillStore},
    sync_engine, sync_metadata, tool_adapters, tool_service,
};
use serde::Serialize;
use std::path::{Path, PathBuf};
/// The sync mode for the project skills directory `agent` writes into.
/// Antigravity does not load a project skill that links outside the
/// workspace (#653, measured with its CLI on macOS), and every link we deploy
/// points into the library, which is outside it. So a directory an installed,
/// enabled Antigravity reads gets copies on every platform, whatever the
/// setting; the other agents sharing that directory read the copies too.
pub(super) fn project_sync_mode(
    store: &SkillStore,
    agent: &str,
    configured_mode: Option<&str>,
) -> sync_engine::SyncMode {
    project_sync_modes(store, configured_mode)(agent)
}

pub(crate) fn project_sync_modes(
    store: &SkillStore,
    configured_mode: Option<&str>,
) -> impl Fn(&str) -> sync_engine::SyncMode {
    let adapters = tool_adapters::all_tool_adapters(store);
    let disabled = tool_service::get_disabled_tools(store);
    let default = sync_engine::configured_sync_mode(configured_mode);
    move |agent| {
        if project_dir_read_by_antigravity(agent, &adapters, |adapter| {
            adapter.is_installed() && !disabled.contains(&adapter.key)
        }) {
            sync_engine::SyncMode::Copy
        } else {
            default
        }
    }
}

/// Whether the project skills directory of `agent` is also Antigravity's,
/// with that same Antigravity adapter `usable`.
fn project_dir_read_by_antigravity(
    agent: &str,
    adapters: &[tool_adapters::ToolAdapter],
    usable: impl Fn(&tool_adapters::ToolAdapter) -> bool,
) -> bool {
    let Some(dir) = adapters
        .iter()
        .find(|adapter| adapter.key == agent)
        .map(|adapter| adapter.project_relative_skills_dir())
        .filter(|dir| !dir.is_empty())
    else {
        return false;
    };
    adapters.iter().any(|adapter| {
        adapter.key == sync_engine::ANTIGRAVITY
            && adapter.project_relative_skills_dir() == dir
            && usable(adapter)
    })
}

/// Push a project skill into the library: overwrite the library skill it
/// matches, or create a new local skill. Without `force`, refuses to overwrite
/// a library copy whose content differs. A copy already in sync is left alone.
pub fn import_project_skill_to_center_internal(
    store: &SkillStore,
    project_id: String,
    skill_relative_path: String,
    agent: String,
    force: bool,
) -> Result<ProjectImportResult, AppError> {
    // The CLI and the app can write the library at the same time, so the
    // destination is resolved and authorized under the lock: a plan made
    // before it could miss a same-named skill another writer just installed
    // and overwrite it without --force.
    let _lock = RepoLock::acquire_foreground("import project skill").map_err(AppError::io)?;
    let (mut outcome, skill) =
        resolve_project_import(store, &project_id, &skill_relative_path, &agent)?;
    if let Some(refusal) = project_import_refusal(&outcome, force) {
        return Err(refusal);
    }
    if outcome.action == ProjectImportAction::Unchanged {
        return Ok(outcome);
    }

    let source_path = PathBuf::from(&skill.path);
    // Write to the library skill the authorized plan matched (by the same
    // find_best_center_match the UI uses), nothing re-derived after it.
    // After updating, bind source_ref so future imports match by exact path.
    let matched = outcome
        .skill_id
        .as_ref()
        .map(|id| store.get_skill_by_id(id))
        .transpose()
        .map_err(AppError::db)?
        .flatten();
    if let Some(ref existing) = matched {
        // Replaced wholesale, so it must lie inside the library (#422).
        let central_path = crate::core::skill_install::library_dir(&existing.central_path)?;
        let result = installer::install_from_local_to_destination(
            &source_path,
            Some(&existing.name),
            &central_path,
        )
        .map_err(AppError::io)?;
        store
            .update_skill_after_install(
                &existing.id,
                &existing.name,
                result.description.as_deref(),
                existing.source_revision.as_deref(),
                existing.remote_revision.as_deref(),
                Some(&result.content_hash),
                "local_only",
            )
            .map_err(AppError::db)?;
        // Only update source_ref when the match was already by source_ref
        // path (not by hash or name). This avoids permanently rebinding
        // unrelated center skills that merely share a name or content.
        let already_matched_by_ref = source_ref_matches_skill_path(
            &skill.path,
            std::fs::canonicalize(&skill.path).ok().as_ref(),
            existing,
        );
        if existing.source_type == "local" && already_matched_by_ref {
            store
                .update_skill_source_ref(&existing.id, &skill.path)
                .map_err(AppError::db)?;
        }
        sync_metadata::write_all_from_db_unlocked(store).map_err(AppError::io)?;
        store.log_audit(
            AuditDraft::new("import")
                .skill(existing.id.clone(), existing.name.clone())
                .detail(format!("from project copy {}", skill.path))
                .ok(),
        );
        outcome.action = ProjectImportAction::Overwrite;
        outcome.skill_id = Some(existing.id.clone());
        outcome.name = existing.name.clone();
        outcome.central_path = Some(existing.central_path.clone());
        return Ok(outcome);
    }

    let result =
        installer::install_from_local(&source_path, Some(&skill.name)).map_err(AppError::io)?;

    let now = chrono::Utc::now().timestamp_millis();
    let id = uuid::Uuid::new_v4().to_string();

    let skill_record = SkillRecord {
        id: id.clone(),
        name: result.name.clone(),
        description: result.description.clone(),
        source_type: "local".to_string(),
        source_ref: Some(skill.path.clone()),
        source_ref_resolved: None,
        source_subpath: None,
        source_branch: None,
        source_revision: None,
        remote_revision: None,
        central_path: result.central_path.to_string_lossy().to_string(),
        content_hash: Some(result.content_hash.clone()),
        enabled: true,
        created_at: now,
        updated_at: now,
        status: "ok".to_string(),
        update_status: "local_only".to_string(),
        last_checked_at: Some(now),
        last_check_error: None,
    };

    store.insert_skill(&skill_record).map_err(AppError::db)?;
    sync_metadata::write_all_from_db_unlocked(store).map_err(AppError::io)?;
    store.log_audit(
        AuditDraft::new("import")
            .skill(id.clone(), result.name.clone())
            .detail(format!("from project copy {}", skill.path))
            .ok(),
    );

    outcome.action = ProjectImportAction::Create;
    outcome.skill_id = Some(id);
    outcome.name = result.name;
    outcome.central_path = Some(skill_record.central_path);
    Ok(outcome)
}
/// Remove exactly the copy a removal plan named. Without `force`, the copy is
/// checked again first.
pub fn remove_planned_project_copy(
    store: &SkillStore,
    project_id: &str,
    target: &ProjectRemovalTarget,
    force: bool,
) -> Result<(), AppError> {
    let record = get_project_record(store, project_id)?;
    ensure_workspace_path_exists(&record)?;
    let group = project_agent_group(store, &record, &target.agent)
        .ok_or_else(|| AppError::not_found(format!("Unknown agent: {}", target.agent)))?;
    let path = PathBuf::from(&target.path);
    let root = std::iter::once(PathBuf::from(&group.skills_root))
        .chain(group.disabled_root.clone())
        .find(|root| path.starts_with(root))
        .ok_or_else(|| AppError::invalid_input("Invalid skill directory path"))?;
    let _guard = crate::core::project_update_lock::ProjectUpdateLock::acquire(&path)?;
    ensure_dir_within_root(&path, &root)?;
    if super::is_copy_project(&record)
        && crate::core::project_deploy::vendored_copy(
            Path::new(&record.path),
            &target.relative_path,
        )
        .as_ref()
            == Some(&path)
    {
        return Err(AppError::invalid_input(
            "Remove the whole vendored skill from the project in the app",
        ));
    }
    if !force {
        ensure_removable(store, &record, &path)?;
    }
    remove_workspace_skill_target(&path)?;
    super::skill_state::clear_override_without_copies(store, &record, &target.relative_path)
}

/// Refuse unless what sits at `target` is a scanned project skill whose
/// removal cannot lose content the library lacks.
fn ensure_removable(
    store: &SkillStore,
    record: &ProjectRecord,
    target: &Path,
) -> Result<(), AppError> {
    let configs = agent_skill_configs(store);
    let variants = read_workspace_skills(record, &configs);
    let all_managed = store.get_all_skills().map_err(AppError::db)?;
    let reason = match variants.iter().find(|v| Path::new(&v.path) == target) {
        None => Some("is not a recognizable skill directory".to_string()),
        Some(variant) => {
            let matched = find_best_center_match(variant, &all_managed);
            let status = classify_sync_status(variant, matched);
            (!removal_is_safe(variant, matched, &status)).then(|| unsafe_removal_reason(&status))
        }
    };
    match reason {
        None => Ok(()),
        Some(reason) => Err(AppError::target_conflict(
            "Refusing to remove a project skill copy that may hold content not in the library",
            vec![TargetConflictDetail {
                path: target.to_string_lossy().to_string(),
                reason,
            }],
        )),
    }
}

// ── Planning shared by the project commands and the projects CLI ──────────
//
// The GUI decides a lot in the frontend before it calls a project command: it
// only offers "add" where nothing sits in the way, and it asks before removing
// a copy that is not in sync. The CLI has no such frontend, so the checks it
// needs live here, where a dry run and the real run read the same answer.

fn get_project_record(store: &SkillStore, project_id: &str) -> Result<ProjectRecord, AppError> {
    store
        .get_project_by_id(project_id)
        .map_err(AppError::db)?
        .ok_or_else(|| AppError::not_found("Workspace not found"))
}

/// A workspace whose folder is gone scans as "no skills", and a deploy into it
/// would `create_dir_all` the project back into existence. Refuse instead.
pub(super) fn ensure_workspace_path_exists(rec: &ProjectRecord) -> Result<(), AppError> {
    if Path::new(&rec.path).is_dir() {
        Ok(())
    } else {
        Err(AppError::invalid_input(format!(
            "Project path does not exist: {}",
            rec.path
        )))
    }
}

/// One project skills directory and the agents that read it. `key` is the
/// agent the directory's row is filed under (the first registered adapter
/// that reads it), which is the key project scans report as `agent`.
#[derive(Serialize, Clone, Debug)]
pub struct ProjectAgentGroup {
    pub key: String,
    pub shared_by: Vec<String>,
    pub skills_root: String,
    #[serde(skip)]
    pub disabled_root: Option<PathBuf>,
}

/// Resolve any agent key to the project directory it writes into. Warp, Cline
/// and GitLab Duo all read `.agents/skills`, and the row is filed under one of
/// them, so a caller naming another member must land on the same directory
/// instead of being told the agent is not available.
pub fn project_agent_group(
    store: &SkillStore,
    rec: &ProjectRecord,
    agent: &str,
) -> Option<ProjectAgentGroup> {
    project_agent_groups(store, rec)
        .into_iter()
        .find(|group| group.shared_by.iter().any(|key| key == agent))
}

fn selected_groups(
    store: &SkillStore,
    project: &ProjectRecord,
    agents: &[String],
) -> Result<Vec<ProjectAgentGroup>, AppError> {
    let available = project_agent_groups(store, project);
    if agents.is_empty() {
        return Ok(available);
    }
    let mut groups: Vec<ProjectAgentGroup> = Vec::new();
    for agent in agents {
        let group = available
            .iter()
            .find(|group| group.shared_by.contains(agent))
            .ok_or_else(|| AppError::not_found(format!("Unknown agent: {agent}")))?;
        if !groups.iter().any(|existing| existing.key == group.key) {
            groups.push(group.clone());
        }
    }
    Ok(groups)
}

/// Read the adapters once, even when several share a directory.
pub fn project_agent_groups(store: &SkillStore, rec: &ProjectRecord) -> Vec<ProjectAgentGroup> {
    if rec.workspace_type == "linked" {
        let key = linked_workspace_agent_key(rec);
        return vec![ProjectAgentGroup {
            shared_by: vec![key.clone()],
            key,
            skills_root: rec.path.clone(),
            disabled_root: rec.disabled_path.as_ref().map(PathBuf::from),
        }];
    }
    let root = Path::new(&rec.path);
    super::agent_skill_groups(store)
        .into_iter()
        .map(|(config, shared_by)| {
            let dir = config.relative_skills_dir;
            ProjectAgentGroup {
                key: config.key,
                shared_by,
                skills_root: root.join(&dir).to_string_lossy().into_owned(),
                disabled_root: Some(root.join(format!("{dir}-disabled"))),
            }
        })
        .collect()
}

fn map_to_group_key(store: &SkillStore, rec: &ProjectRecord, agent: String) -> String {
    project_agent_group(store, rec, &agent)
        .map(|group| group.key)
        .unwrap_or(agent)
}

/// The scanned copy of a skill directory for one directory group. Exact match
/// first; on a case-insensitive filesystem the directory may differ in case.
fn find_variant<'a>(
    variants: &'a [project_scanner::ProjectSkillInfo],
    agent: &str,
    relative_path: &str,
) -> Option<&'a project_scanner::ProjectSkillInfo> {
    variants
        .iter()
        .find(|v| v.agent == agent && v.relative_path == relative_path)
        .or_else(|| {
            variants
                .iter()
                .find(|v| v.agent == agent && v.relative_path.eq_ignore_ascii_case(relative_path))
        })
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProjectDeployState {
    Create,
    AlreadyDeployed,
    Conflict,
}

#[derive(Serialize, Clone, Debug)]
pub struct ProjectDeployTarget {
    pub skill_id: String,
    pub skill: String,
    pub agent: String,
    pub shared_by: Vec<String>,
    pub path: String,
    pub state: ProjectDeployState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sync_status: Option<String>,
    #[serde(skip)]
    source: PathBuf,
    #[serde(skip)]
    vendor_in: Option<PathBuf>,
}

/// Decide, without writing, what deploying `skill_ids` to `agents` in a
/// project would do for each (skill, directory) pair: create it, find this
/// very skill already there, or find something else in the way.
///
/// Agents must be installed and enabled (any member of a shared directory
/// counts, as in the project's agent rows); linked workspaces accept only
/// their own key.
pub fn plan_project_deploy(
    store: &SkillStore,
    project_id: &str,
    skill_ids: &[String],
    agents: &[String],
) -> Result<Vec<ProjectDeployTarget>, AppError> {
    let project = get_project_record(store, project_id)?;
    ensure_workspace_path_exists(&project)?;
    if agents.is_empty() {
        return Err(AppError::invalid_input("No agent selected"));
    }

    let groups = selected_groups(store, &project, agents)?;
    if project.workspace_type != "linked" {
        let rows = project_agent_targets_for_record(store, &project);
        for group in &groups {
            let agent = &group.key;
            let row = rows
                .iter()
                .find(|row| row.key == group.key)
                .ok_or_else(|| AppError::not_found(format!("Unknown agent: {}", agent)))?;
            if !row.installed {
                return Err(AppError::invalid_input(format!(
                    "Agent is not installed: {}",
                    agent
                )));
            }
            if !row.enabled {
                return Err(AppError::invalid_input(format!(
                    "Agent is disabled: {}",
                    agent
                )));
            }
        }
    }

    let configs = agent_skill_configs(store);
    let variants = read_workspace_skills(&project, &configs);
    let all_managed = store.get_all_skills().map_err(AppError::db)?;

    let mut plan = Vec::new();
    for skill_id in skill_ids {
        let skill = all_managed
            .iter()
            .find(|skill| &skill.id == skill_id)
            .ok_or_else(|| AppError::not_found("Skill not found"))?;
        let source = PathBuf::from(&skill.central_path);
        // The write copies or links this directory; without it the run fails,
        // so the plan (and with it a dry run) fails first.
        if !source.is_dir() {
            return Err(AppError::not_found(format!(
                "Library copy of \"{}\" is missing: {}",
                skill.name,
                source.display()
            )));
        }
        let dir_name = sync_engine::target_dir_name(&source, &skill.name);
        ensure_safe_skill_relative_path(&dir_name)?;

        for group in &groups {
            let enabled_path = Path::new(&group.skills_root).join(&dir_name);
            let disabled_path = group
                .disabled_root
                .as_ref()
                .map(|root| root.join(&dir_name));
            // symlink_metadata, not exists(): a dangling link is in the way too.
            let occupied = std::iter::once(enabled_path.clone())
                .chain(disabled_path)
                .find(|path| std::fs::symlink_metadata(path).is_ok());

            let (state, sync_status, path) = match occupied {
                None => (ProjectDeployState::Create, None, enabled_path),
                Some(path) => {
                    let variant = find_variant(&variants, &group.key, &dir_name);
                    let matched = variant.and_then(|v| find_best_center_match(v, &all_managed));
                    match (variant, matched) {
                        (Some(variant), Some(matched)) if matched.id == skill.id => (
                            ProjectDeployState::AlreadyDeployed,
                            Some(classify_sync_status(variant, Some(matched))),
                            path,
                        ),
                        _ => (ProjectDeployState::Conflict, None, path),
                    }
                }
            };
            plan.push(ProjectDeployTarget {
                skill_id: skill.id.clone(),
                skill: skill.name.clone(),
                agent: group.key.clone(),
                shared_by: group.shared_by.clone(),
                path: path.to_string_lossy().to_string(),
                state,
                sync_status,
                source: source.clone(),
                vendor_in: super::is_copy_project(&project).then(|| PathBuf::from(&project.path)),
            });
        }
    }

    // Two library skills whose directories share a name (`a/demo`, `b/demo`)
    // would both be written to one project directory; only the first would
    // land. Refuse the batch instead of reporting both as created.
    let mut collisions: Vec<TargetConflictDetail> = Vec::new();
    for (index, target) in plan.iter().enumerate() {
        if target.state != ProjectDeployState::Create {
            continue;
        }
        if let Some(earlier) = plan[..index].iter().find(|earlier| {
            earlier.state == ProjectDeployState::Create
                && earlier.path == target.path
                && earlier.skill_id != target.skill_id
        }) {
            collisions.push(TargetConflictDetail {
                path: target.path.clone(),
                // Names alone can match (both frontmatter names may be
                // "demo"), so say which library directories collide.
                reason: format!(
                    "skills \"{}\" ({}) and \"{}\" ({}) would both be written here",
                    earlier.skill,
                    earlier.source.display(),
                    target.skill,
                    target.source.display()
                ),
            });
        }
    }
    if !collisions.is_empty() {
        return Err(AppError::target_conflict(
            format!(
                "Refusing to deploy: {} project target(s) would receive two different skills",
                collisions.len()
            ),
            collisions,
        ));
    }
    Ok(plan)
}

/// The refusal for a deploy plan that has something else in the way, in the
/// shape the CLI envelope and the frontend already read. `None` when clear.
pub fn project_deploy_conflicts(plan: &[ProjectDeployTarget]) -> Option<AppError> {
    let conflicts: Vec<TargetConflictDetail> = plan
        .iter()
        .filter(|target| target.state == ProjectDeployState::Conflict)
        .map(|target| TargetConflictDetail {
            path: target.path.clone(),
            reason: "exists and is not this library skill".to_string(),
        })
        .collect();
    if conflicts.is_empty() {
        return None;
    }
    Some(AppError::target_conflict(
        format!(
            "Refusing to deploy: {} of {} project target(s) already hold something else",
            conflicts.len(),
            plan.len()
        ),
        conflicts,
    ))
}

/// Write the `Create` targets of a plan. Callers decide first what to do about
/// conflicts and existing copies; NoClobber still refuses anything that
/// appeared since the plan was made.
pub fn apply_project_deploy(
    store: &SkillStore,
    plan: &[ProjectDeployTarget],
) -> Result<(), AppError> {
    let configured_mode = store.get_setting("sync_mode").map_err(AppError::db)?;
    let mode_for = project_sync_modes(store, configured_mode.as_deref());
    let configs = agent_skill_configs(store);
    // Two agents can resolve to the same project skills root; write it once.
    let mut written: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    for target in plan
        .iter()
        .filter(|target| target.state == ProjectDeployState::Create)
    {
        let target_dir = PathBuf::from(&target.path);
        if !written.insert(target_dir.clone()) {
            continue;
        }
        let _guard = crate::core::project_update_lock::ProjectUpdateLock::acquire(&target_dir)?;
        if let Some(root) = &target.vendor_in {
            let name = sync_engine::target_dir_name(&target.source, &target.skill);
            let failures = crate::core::project_deploy::deploy_copy_mode(
                root,
                &configs,
                &target.source,
                &name,
                std::slice::from_ref(&target.agent),
            )
            .map_err(AppError::io)?;
            if let Some(failure) = failures.first() {
                return Err(AppError::io(&failure.error));
            }
            continue;
        }
        if let Some(parent) = target_dir.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mode = mode_for(&target.agent);
        sync_engine::sync_skill(
            &target.source,
            &target_dir,
            mode,
            sync_engine::ReplacePolicy::NoClobber,
        )
        .map_err(AppError::io)?;
    }
    Ok(())
}

#[derive(Serialize, Clone, Debug)]
pub struct ProjectRemovalTarget {
    pub skill_id: String,
    pub skill: String,
    pub agent: String,
    pub shared_by: Vec<String>,
    pub relative_path: String,
    pub path: String,
    pub sync_status: String,
    /// False when the copy may hold content the library does not have.
    pub safe: bool,
}

/// Only a hash match proves a copy holds nothing of its own; `center_newer`
/// is reached after the hashes already differed (see pushSkillToCenterAndAlign
/// in ProjectDetail.tsx). A symlink holds no content of its own either.
///
/// A link is safe only when it resolves to the matched library skill's own
/// directory, i.e. it is our deployment. A link the user made to somewhere
/// else is their configuration, whatever its target holds.
fn removal_is_safe(
    variant: &project_scanner::ProjectSkillInfo,
    matched: Option<&SkillRecord>,
    sync_status: &str,
) -> bool {
    let is_link =
        std::fs::symlink_metadata(&variant.path).is_ok_and(|meta| meta.file_type().is_symlink());
    if is_link {
        return matched.is_some_and(|managed| {
            match (
                dunce::canonicalize(&variant.path),
                dunce::canonicalize(&managed.central_path),
            ) {
                (Ok(link_target), Ok(library_copy)) => link_target == library_copy,
                _ => false,
            }
        });
    }
    // A real copy needs equal hashes *and* nothing the library copy lacks:
    // the hash skips `.gitignore`, `.git` and links, so equal hashes alone
    // would let those go with it (#593). An unreadable entry is not proof of
    // absence, so an error here is unsafe too.
    sync_status == "in_sync"
        && matched.is_some_and(|managed| {
            crate::core::removals::removed_paths(
                Path::new(&variant.path),
                Path::new(&managed.central_path),
            )
            .is_ok_and(|extra| extra.is_empty())
        })
}

/// Why a copy is not safe to remove. An in-sync copy can only be unsafe
/// because it holds entries the hash does not see.
fn unsafe_removal_reason(sync_status: &str) -> String {
    if sync_status == "in_sync" {
        "has content not in the library (files the library copy lacks, such as .gitignore, .git or links)".to_string()
    } else {
        format!("has content not in the library (sync status: {sync_status})")
    }
}

/// The project copies of library skills `skill_ids` that an undeploy would
/// remove. Empty `agents` means every directory of the project. Agents that
/// are disabled or uninstalled are accepted, so stale copies can be cleaned.
/// Copies that match no library skill (`project_only`) are never listed.
pub fn plan_project_undeploy(
    store: &SkillStore,
    project_id: &str,
    skill_ids: &[String],
    agents: &[String],
) -> Result<Vec<ProjectRemovalTarget>, AppError> {
    let project = get_project_record(store, project_id)?;
    ensure_workspace_path_exists(&project)?;

    let groups = selected_groups(store, &project, agents)?;
    let configs = agent_skill_configs(store);
    let variants = read_workspace_skills(&project, &configs);
    let all_managed = store.get_all_skills().map_err(AppError::db)?;
    if skill_ids
        .iter()
        .any(|id| !all_managed.iter().any(|skill| &skill.id == id))
    {
        return Err(AppError::not_found("Skill not found"));
    }

    let mut plan = Vec::new();
    for variant in &variants {
        let Some(group) = groups.iter().find(|group| group.key == variant.agent) else {
            continue;
        };
        let Some(matched) = find_best_center_match(variant, &all_managed) else {
            continue;
        };
        if !skill_ids.contains(&matched.id) {
            continue;
        }
        if super::is_copy_project(&project)
            && crate::core::project_deploy::is_vendored_agent(&configs, &group.key)
        {
            return Err(AppError::invalid_input(
                "Remove the whole vendored skill from the project in the app",
            ));
        }
        let sync_status = classify_sync_status(variant, Some(matched));
        plan.push(ProjectRemovalTarget {
            skill_id: matched.id.clone(),
            skill: matched.name.clone(),
            agent: group.key.clone(),
            shared_by: group.shared_by.clone(),
            relative_path: variant.relative_path.clone(),
            path: variant.path.clone(),
            safe: removal_is_safe(variant, Some(matched), &sync_status),
            sync_status,
        });
    }
    Ok(plan)
}

/// The refusal for removals that could lose content. `None` when all are safe.
pub fn project_removal_conflicts(plan: &[ProjectRemovalTarget]) -> Option<AppError> {
    let conflicts: Vec<TargetConflictDetail> = plan
        .iter()
        .filter(|target| !target.safe)
        .map(|target| TargetConflictDetail {
            path: target.path.clone(),
            reason: unsafe_removal_reason(&target.sync_status),
        })
        .collect();
    if conflicts.is_empty() {
        return None;
    }
    Some(AppError::target_conflict(
        format!(
            "Refusing to remove {} project skill copy(ies) that may hold content not in the library",
            conflicts.len()
        ),
        conflicts,
    ))
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProjectImportAction {
    Create,
    Unchanged,
    Overwrite,
}

#[derive(Serialize, Clone, Debug)]
pub struct ProjectImportResult {
    pub action: ProjectImportAction,
    pub skill_id: Option<String>,
    pub name: String,
    pub central_path: Option<String>,
    pub agent: String,
    pub relative_path: String,
    pub path: String,
}

/// Find the project copy an import reads and decide what it would do to the
/// library. Refuses when more than one copy of the skill in the project holds
/// content the library lacks: there is then no copy that is safe to push, the
/// rule pushSkillToCenterAndAlign (ProjectDetail.tsx) enforces in the GUI.
fn resolve_project_import(
    store: &SkillStore,
    project_id: &str,
    skill_relative_path: &str,
    agent: &str,
) -> Result<(ProjectImportResult, project_scanner::ProjectSkillInfo), AppError> {
    ensure_safe_skill_relative_path(skill_relative_path)?;
    let project = get_project_record(store, project_id)?;
    ensure_workspace_path_exists(&project)?;
    let group_key = map_to_group_key(store, &project, agent.to_string());

    let configs = agent_skill_configs(store);
    let variants = read_workspace_skills(&project, &configs);
    let skill = variants
        .iter()
        .find(|s| s.relative_path == skill_relative_path && s.agent == group_key)
        .cloned()
        .ok_or_else(|| AppError::not_found("Skill not found in workspace"))?;
    let all_managed = store.get_all_skills().map_err(AppError::db)?;

    let skill = vendored_variant(&project, &variants, &skill)
        .cloned()
        .unwrap_or(skill);
    let key = skill.relative_path.to_lowercase();
    let unsynced: Vec<&project_scanner::ProjectSkillInfo> = variants
        .iter()
        .filter(|v| v.alias_of.is_none() && v.relative_path.to_lowercase() == key)
        .filter(|v| classify_sync_status(v, find_best_center_match(v, &all_managed)) != "in_sync")
        .collect();
    if unsynced.len() > 1 {
        return Err(AppError::target_conflict(
            format!(
                "Refusing to import: {} copies of this skill in the project hold content not in the library, so no single copy is safe to push",
                unsynced.len()
            ),
            unsynced
                .iter()
                .map(|v| TargetConflictDetail {
                    path: v.path.clone(),
                    reason: "another copy of this skill also differs from the library".to_string(),
                })
                .collect(),
        ));
    }

    let matched = find_best_center_match(&skill, &all_managed);
    if matched.is_none() {
        // The same name check install_from_local applies to a new skill, so
        // a dry run refuses a name the import itself would refuse.
        installer::resolve_local_skill_name(Path::new(&skill.path), Some(&skill.name))
            .map_err(|e| AppError::invalid_input(e.to_string()))?;
    }
    let action = match matched {
        None => ProjectImportAction::Create,
        Some(managed) if classify_sync_status(&skill, Some(managed)) == "in_sync" => {
            ProjectImportAction::Unchanged
        }
        Some(_) => ProjectImportAction::Overwrite,
    };
    Ok((
        ProjectImportResult {
            action,
            skill_id: matched.map(|m| m.id.clone()),
            name: matched
                .map(|m| m.name.clone())
                .unwrap_or_else(|| skill.name.clone()),
            central_path: matched.map(|m| m.central_path.clone()),
            agent: group_key,
            relative_path: skill.relative_path.clone(),
            path: skill.path.clone(),
        },
        skill,
    ))
}

/// The refusal an import plan meets without `force`: overwriting a library
/// copy whose content differs. Shared so a dry run refuses what the run would.
pub fn project_import_refusal(plan: &ProjectImportResult, force: bool) -> Option<AppError> {
    if plan.action != ProjectImportAction::Overwrite || force {
        return None;
    }
    Some(AppError::target_conflict(
        format!(
            "Refusing to overwrite the library copy of \"{}\": its content differs from the project copy",
            plan.name
        ),
        vec![TargetConflictDetail {
            path: plan.central_path.clone().unwrap_or_default(),
            reason: "library copy differs from the project copy".to_string(),
        }],
    ))
}

/// What importing a project skill would do, without writing anything.
pub fn plan_project_import(
    store: &SkillStore,
    project_id: &str,
    skill_relative_path: &str,
    agent: &str,
) -> Result<ProjectImportResult, AppError> {
    resolve_project_import(store, project_id, skill_relative_path, agent).map(|(plan, _)| plan)
}

#[cfg(test)]
#[path = "planning_tests.rs"]
mod tests;
