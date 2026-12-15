//! `skills install` (local, git or skills.sh), `remove`, and the skills.sh `search`.

use app_lib::commands::skills as cmd;
use app_lib::core::{path_guard, skill_metadata, well_known};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use anyhow::{anyhow, bail};
use app_lib::core::{
    git_fetcher, installer, repo_lock::RepoLock, skill_delete, skill_install,
    skill_store::SkillStore, skillssh_api,
};

use crate::output::map_app_err;
use crate::presets::resolve_scenario;
use crate::reports::{InstallReport, RemoveReport, SearchHit};
use crate::skills::list::resolve_skill;

pub(crate) enum InstallKind {
    WellKnown,
    Local,
    Git,
    Skillssh,
}

pub(crate) enum SyncTarget {
    None,
    Active,
    Specific(String),
}

// ── install ───────────────────────────────────────────────────────────────

pub(crate) fn classify_ref(
    reference: &str,
    force_local: bool,
    force_git: bool,
    force_skillssh: bool,
) -> anyhow::Result<InstallKind> {
    if force_local {
        return Ok(InstallKind::Local);
    }
    if well_known::is_site_ref(reference) {
        return Ok(InstallKind::WellKnown);
    }
    if force_git {
        return Ok(InstallKind::Git);
    }
    if force_skillssh {
        return Ok(InstallKind::Skillssh);
    }

    if reference.starts_with("./")
        || reference.starts_with("../")
        || reference.starts_with('/')
        || reference.starts_with("~/")
    {
        return Ok(InstallKind::Local);
    }

    if reference.contains("://") || reference.ends_with(".git") || reference.starts_with("git@") {
        return Ok(InstallKind::Git);
    }

    if is_skillssh_shorthand(reference) {
        return Ok(InstallKind::Skillssh);
    }

    bail!(
        "ambiguous ref '{}'; pass --local, --git, or --skillssh to disambiguate",
        reference
    )
}

fn is_skillssh_shorthand(s: &str) -> bool {
    // owner/repo, owner/repo/skill, owner/repo@skill
    fn seg_ok(s: &str) -> bool {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '-'))
    }
    let (head, _at_skill) = match s.split_once('@') {
        Some((h, t)) if seg_ok(t) => (h, Some(t)),
        Some(_) => return false,
        None => (s, None),
    };
    let parts: Vec<&str> = head.split('/').collect();
    (parts.len() == 2 || parts.len() == 3) && parts.iter().all(|p| seg_ok(p))
}

fn resolve_sync_target(store: &SkillStore, target: &SyncTarget) -> anyhow::Result<Option<String>> {
    match target {
        SyncTarget::None => Ok(None),
        SyncTarget::Active => Ok(store.get_active_scenario_id()?),
        SyncTarget::Specific(ref_) => {
            let scenario = resolve_scenario(store, ref_)?;
            Ok(Some(scenario.id))
        }
    }
}

pub(crate) fn run_install(
    store: &SkillStore,
    reference: &str,
    name: Option<&str>,
    kind: InstallKind,
    sync: SyncTarget,
) -> anyhow::Result<InstallReport> {
    let preset_id = resolve_sync_target(store, &sync)?;
    let synced = preset_id.is_some();

    let (skill_id, install_name, central_path, source_type) = match kind {
        InstallKind::WellKnown => {
            install_well_known_action(store, reference, name, preset_id.as_deref())?
        }
        InstallKind::Local => install_local_action(store, reference, name, preset_id.as_deref())?,
        InstallKind::Git => install_git_action(store, reference, name, preset_id.as_deref())?,
        InstallKind::Skillssh => install_skillssh_action(store, reference, preset_id.as_deref())?,
    };

    Ok(InstallReport {
        ok: true,
        skill_id,
        name: install_name,
        central_path,
        source_type,
        synced,
        preset_id,
    })
}

/// A source with no skill, or several, where `skills install` takes exactly
/// one. It has its own envelope codes so an agent can tell "pick one of these"
/// from a failed command, and the candidates ride along in `details`.
#[derive(Debug)]
pub(crate) struct SkillSelectionError {
    pub(crate) code: &'static str,
    message: String,
    pub(crate) candidates: Vec<SkillCandidate>,
}

#[derive(Debug, Serialize)]
pub(crate) struct SkillCandidate {
    /// The skill's folder relative to the repository root (or the given
    /// folder), with `/` separators; `.` when that root is the skill.
    path: String,
    name: String,
}

impl std::fmt::Display for SkillSelectionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for SkillSelectionError {}

/// The one skill folder at `dir`: `dir` itself when it holds a SKILL.md,
/// otherwise its single nested skill. Installing anything else would copy a
/// container of skills into the library as one broken skill. `root` bounds the
/// search and is what reported paths are relative to.
fn single_skill_dir(root: &Path, dir: &Path) -> anyhow::Result<PathBuf> {
    let mut found: Vec<PathBuf> = cmd::collect_git_skill_dirs(dir)
        .into_iter()
        // The scan follows directory links; one that leaves the source is not
        // part of it.
        .filter(|candidate| path_guard::is_path_safe(root, candidate))
        .collect();
    if found.len() == 1 {
        return Ok(found.remove(0));
    }
    if found.is_empty() {
        return Err(SkillSelectionError {
            code: "SKILL_NOT_FOUND",
            message: "no skill found: the source has no folder containing a SKILL.md".to_string(),
            candidates: Vec::new(),
        }
        .into());
    }
    let candidates: Vec<SkillCandidate> = found
        .iter()
        .map(|path| SkillCandidate {
            path: git_fetcher::relative_subpath(root, path)
                .map(|p| p.replace('\\', "/"))
                .unwrap_or_else(|| ".".to_string()),
            name: skill_metadata::parse_skill_md(path)
                .name
                .unwrap_or_else(|| {
                    path.file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default()
                }),
        })
        .collect();
    let listed: Vec<&str> = candidates.iter().map(|c| c.path.as_str()).collect();
    Err(SkillSelectionError {
        code: "MULTIPLE_SKILLS_FOUND",
        message: format!(
            "the source holds {} skills; install one at a time by pointing at its folder \
             (on GitHub: https://github.com/<owner>/<repo>/tree/<branch>/<path>): {}",
            candidates.len(),
            listed.join(", ")
        ),
        candidates,
    }
    .into())
}

fn install_well_known_action(
    store: &SkillStore,
    site_url: &str,
    name: Option<&str>,
    active_scenario: Option<&str>,
) -> anyhow::Result<(String, String, String, String)> {
    let downloaded = well_known::download_site_skill(site_url, store.proxy_url().as_deref())?;
    let result = (|| -> anyhow::Result<(String, String, String)> {
        let _lock = RepoLock::acquire_foreground("cli install website skill")?;
        let (skill_id, install_result) = skill_install::install_site_skill_dir(
            store,
            site_url,
            &downloaded.skill_dir,
            name,
            &downloaded.resolved_url,
            downloaded.revision.clone(),
            active_scenario,
        )
        .map_err(map_app_err)?;
        let central_path = install_result.central_path.to_string_lossy().to_string();
        Ok((skill_id, install_result.name, central_path))
    })();
    well_known::cleanup_temp(&downloaded.temp_dir);
    let (skill_id, install_name, central_path) = result?;
    Ok((
        skill_id,
        install_name,
        central_path,
        "well-known".to_string(),
    ))
}
fn install_local_action(
    store: &SkillStore,
    reference: &str,
    name: Option<&str>,
    active_scenario: Option<&str>,
) -> anyhow::Result<(String, String, String, String)> {
    let path = expand_path(reference)?;
    if !path.exists() {
        bail!("local path does not exist: {}", path.display());
    }

    let path = if path.is_dir() {
        single_skill_dir(&path, &path)?
    } else {
        path
    };
    let _lock = RepoLock::acquire_foreground("cli install local")?;
    let result = installer::install_from_local(&path, name)?;
    let metadata = skill_install::InstallSourceMetadata {
        source_type: "local".to_string(),
        source_ref: Some(path.to_string_lossy().to_string()),
        source_ref_resolved: None,
        source_subpath: None,
        source_branch: None,
        source_revision: None,
        remote_revision: None,
        update_status: "local_only".to_string(),
    };
    let central_path = result.central_path.to_string_lossy().to_string();
    let install_name = result.name.clone();
    let skill_id =
        skill_install::store_installed_skill_unlocked(store, &result, &metadata, active_scenario)
            .map_err(map_app_err)?;
    Ok((skill_id, install_name, central_path, "local".to_string()))
}

fn install_git_action(
    store: &SkillStore,
    repo_url: &str,
    name: Option<&str>,
    active_scenario: Option<&str>,
) -> anyhow::Result<(String, String, String, String)> {
    git_fetcher::validate_git_url(repo_url)?;
    let proxy_url = store.proxy_url();
    let parsed = git_fetcher::parse_git_source_resolved(repo_url, proxy_url.as_deref());
    let cancel = Arc::new(AtomicBool::new(false));
    let temp_dir = git_fetcher::clone_repo_ref_scoped(
        &parsed.clone_url,
        parsed.branch.as_deref(),
        parsed.subpath.as_deref(),
        Some(&cancel),
        proxy_url.as_deref(),
        None,
    )?;
    let result = (|| -> anyhow::Result<(String, String, String)> {
        let _lock = RepoLock::acquire_foreground("cli install git")?;
        let skill_dir =
            skill_install::resolve_skill_dir(&temp_dir, parsed.subpath.as_deref(), None)
                .map_err(map_app_err)?;
        let skill_dir = single_skill_dir(&temp_dir, &skill_dir)?;
        let revision = git_fetcher::get_head_revision(&temp_dir)?;
        let install_result = installer::install_from_git_dir(&skill_dir, name)?;
        let metadata = skill_install::InstallSourceMetadata {
            source_type: "git".to_string(),
            source_ref: Some(parsed.original_url.clone()),
            source_ref_resolved: Some(parsed.clone_url.clone()),
            source_subpath: git_fetcher::relative_subpath(&temp_dir, &skill_dir),
            source_branch: parsed.branch.clone(),
            source_revision: Some(revision.clone()),
            remote_revision: Some(revision),
            update_status: "up_to_date".to_string(),
        };
        let central_path = install_result.central_path.to_string_lossy().to_string();
        let install_name = install_result.name.clone();
        let skill_id = skill_install::store_installed_skill_unlocked(
            store,
            &install_result,
            &metadata,
            active_scenario,
        )
        .map_err(map_app_err)?;
        Ok((skill_id, install_name, central_path))
    })();
    git_fetcher::cleanup_temp(&temp_dir);
    let (skill_id, install_name, central_path) = result?;
    Ok((skill_id, install_name, central_path, "git".to_string()))
}

fn install_skillssh_action(
    store: &SkillStore,
    shorthand: &str,
    active_scenario: Option<&str>,
) -> anyhow::Result<(String, String, String, String)> {
    let (source, skill_id_field) = parse_skillssh_shorthand(shorthand)?;
    let proxy_url = store.proxy_url();
    let repo_url = format!("https://github.com/{}.git", source);
    let cancel = Arc::new(AtomicBool::new(false));
    let temp_dir =
        git_fetcher::clone_repo_ref(&repo_url, None, Some(&cancel), proxy_url.as_deref())?;
    let result = (|| -> anyhow::Result<(String, String, String)> {
        let _lock = RepoLock::acquire_foreground("cli install skillssh")?;
        let skill_dir = skill_install::resolve_skill_dir(&temp_dir, None, Some(&skill_id_field))
            .map_err(map_app_err)?;
        let revision = git_fetcher::get_head_revision(&temp_dir)?;
        let source_ref = format!("{}/{}", source, skill_id_field);
        let (install_name, destination) =
            skill_install::resolve_skillssh_install_target(store, &source_ref, &skill_id_field)
                .map_err(map_app_err)?;
        let install_result =
            installer::install_skill_dir_to_destination(&skill_dir, &install_name, &destination)?;
        let metadata = skill_install::InstallSourceMetadata {
            source_type: "skillssh".to_string(),
            source_ref: Some(source_ref),
            source_ref_resolved: Some(repo_url.clone()),
            source_subpath: git_fetcher::relative_subpath(&temp_dir, &skill_dir),
            source_branch: None,
            source_revision: Some(revision.clone()),
            remote_revision: Some(revision),
            update_status: "up_to_date".to_string(),
        };
        let central_path = install_result.central_path.to_string_lossy().to_string();
        let skill_id = skill_install::store_installed_skill_unlocked(
            store,
            &install_result,
            &metadata,
            active_scenario,
        )
        .map_err(map_app_err)?;
        Ok((skill_id, install_name, central_path))
    })();
    git_fetcher::cleanup_temp(&temp_dir);
    let (skill_id, install_name, central_path) = result?;
    Ok((skill_id, install_name, central_path, "skillssh".to_string()))
}

/// Parse `owner/repo`, `owner/repo@skill`, or `owner/repo/skill` into
/// (source = "owner/repo", skill_id) — matching SkillsMP / install_from_skillssh.
fn parse_skillssh_shorthand(s: &str) -> anyhow::Result<(String, String)> {
    if let Some((head, skill_id)) = s.split_once('@') {
        if head.split('/').count() != 2 {
            bail!("invalid shorthand: '{s}' (expected owner/repo@skill)");
        }
        return Ok((head.to_string(), skill_id.to_string()));
    }
    let parts: Vec<&str> = s.split('/').collect();
    match parts.len() {
        2 => Ok((s.to_string(), parts[1].to_string())),
        3 => Ok((format!("{}/{}", parts[0], parts[1]), parts[2].to_string())),
        _ => bail!("invalid shorthand: '{s}'"),
    }
}

pub(crate) fn expand_path(s: &str) -> anyhow::Result<PathBuf> {
    if let Some(rest) = s.strip_prefix("~/") {
        let home = dirs_home()?;
        return Ok(home.join(rest));
    }
    if s == "~" {
        return dirs_home();
    }
    Ok(PathBuf::from(s))
}

fn dirs_home() -> anyhow::Result<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| anyhow!("HOME env var not set"))
}

// ── remove ────────────────────────────────────────────────────────────────

pub(crate) fn run_remove(
    store: &SkillStore,
    references: &[String],
    yes: bool,
    dry_run: bool,
) -> anyhow::Result<RemoveReport> {
    if references.is_empty() {
        bail!("no skill ref provided");
    }
    let mut ids = Vec::new();
    let mut failed = Vec::new();
    for r in references {
        match resolve_skill(store, r) {
            Ok(skill) => ids.push(skill.id),
            Err(e) => failed.push(format!("{r}: {e}")),
        }
    }

    if !failed.is_empty() {
        bail!("could not resolve every skill: {}", failed.join("; "));
    }
    if dry_run {
        return Ok(RemoveReport {
            ok: true,
            deleted: ids.len(),
            failed,
            dry_run: true,
        });
    }
    if !yes {
        bail!("refusing to delete {} skill(s) without --yes", ids.len());
    }

    let result = skill_delete::delete_managed_skills_by_ids(store, &ids).map_err(map_app_err)?;
    for missing in result.failed {
        failed.push(format!("{missing}: not found"));
    }
    Ok(RemoveReport {
        ok: true,
        deleted: result.deleted,
        failed,
        dry_run: false,
    })
}

// ── search ────────────────────────────────────────────────────────────────

pub(crate) fn run_search(
    store: &SkillStore,
    query: &str,
    limit: Option<usize>,
) -> anyhow::Result<Vec<SearchHit>> {
    let proxy_url = store.proxy_url();
    let bounded = limit.unwrap_or(60).clamp(1, 300);
    let hits = skillssh_api::search_skills(query, bounded, proxy_url.as_deref())?;
    Ok(hits
        .into_iter()
        .map(|s| {
            // A source with no `/` is a website, listed under /site/ on skills.sh;
            // that URL is also what `skills install` accepts for it.
            let (install_ref, skills_sh_url) = if s.source.contains('/') {
                (
                    format!("{}/{}", s.source, s.skill_id),
                    format!("https://skills.sh/{}/{}", s.source, s.skill_id),
                )
            } else {
                let url = format!("https://skills.sh/site/{}/{}", s.source, s.skill_id);
                (url.clone(), url)
            };
            SearchHit {
                install_ref,
                name: s.name,
                source: s.source,
                skill_id: s.skill_id,
                installs: s.installs,
                skills_sh_url,
            }
        })
        .collect())
}

#[cfg(test)]
mod selection_tests {
    use super::*;
    use crate::output::error_envelope;
    use std::fs;
    use tempfile::tempdir;
    fn write_skill(dir: &Path, name: &str) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("SKILL.md"), format!("---\nname: {name}\n---\n")).unwrap();
    }

    /// `skills install <repo>` on a repository that groups its skills under
    /// `skills/` used to copy that whole folder in as one skill and report
    /// success. It must refuse and name the skills to choose from instead.
    #[test]
    fn a_source_with_several_skills_is_refused_with_its_candidates() {
        let tmp = tempdir().unwrap();
        let repo = tmp.path();
        write_skill(&repo.join("skills/alpha"), "alpha");
        write_skill(&repo.join("skills/beta"), "beta-name");

        let err = single_skill_dir(repo, &repo.join("skills")).unwrap_err();
        let envelope = error_envelope(&err);
        assert_eq!(envelope["ok"], false);
        assert_eq!(envelope["code"], "MULTIPLE_SKILLS_FOUND");
        let candidates = envelope["details"]["candidates"].as_array().unwrap();
        assert_eq!(candidates.len(), 2);
        // Relative to the repository root, so the path can go straight into a
        // `…/tree/<branch>/<path>` URL.
        assert_eq!(candidates[0]["path"], "skills/alpha");
        assert_eq!(candidates[0]["name"], "alpha");
        assert_eq!(candidates[1]["path"], "skills/beta");
        assert_eq!(candidates[1]["name"], "beta-name");
    }

    #[test]
    fn a_source_with_no_skill_is_refused() {
        let tmp = tempdir().unwrap();
        fs::create_dir_all(tmp.path().join("docs")).unwrap();

        let err = single_skill_dir(tmp.path(), tmp.path()).unwrap_err();
        let envelope = error_envelope(&err);
        assert_eq!(envelope["code"], "SKILL_NOT_FOUND");
        assert!(envelope.get("details").is_none());
    }

    #[test]
    fn a_source_with_one_skill_resolves_to_it() {
        let tmp = tempdir().unwrap();
        let root = tmp.path();
        write_skill(root, "root-skill");
        assert_eq!(single_skill_dir(root, root).unwrap(), root);

        let nested = tempdir().unwrap();
        write_skill(&nested.path().join("skills/only"), "only");
        assert_eq!(
            single_skill_dir(nested.path(), nested.path()).unwrap(),
            nested.path().join("skills/only")
        );
    }

    /// The scan follows directory links, so a link to a skill elsewhere on
    /// disk must not count as one of the source's skills.
    #[cfg(unix)]
    #[test]
    fn a_linked_skill_outside_the_source_is_not_a_candidate() {
        let outside = tempdir().unwrap();
        write_skill(&outside.path().join("elsewhere"), "elsewhere");
        let tmp = tempdir().unwrap();
        let root = tmp.path();
        write_skill(&root.join("skills/inside"), "inside");
        std::os::unix::fs::symlink(outside.path().join("elsewhere"), root.join("skills/linked"))
            .unwrap();

        assert_eq!(
            single_skill_dir(root, &root.join("skills")).unwrap(),
            root.join("skills/inside")
        );
    }

    use crate::skills::adopt::run_adopt;
    /// A dry run has to fail where the real run fails; it used to preview a
    /// success for refs it could not resolve, and for an adopt `--git-url`
    /// the real run refuses.
    #[test]
    fn dry_runs_refuse_what_the_real_run_refuses() {
        let tmp = tempdir().unwrap();
        let store = SkillStore::new(&tmp.path().join("skills.db")).unwrap();
        let missing = vec!["no-such-skill".to_string()];
        assert!(run_remove(&store, &missing, false, true).is_err());

        let scan = tmp.path().join("agent-skills");
        write_skill(&scan.join("one"), "one");
        write_skill(&scan.join("two"), "two");
        let err = run_adopt(
            &store,
            &[scan],
            Some("https://github.com/owner/repo/tree/main/one"),
            None,
            true,
        )
        .unwrap_err();
        assert!(format!("{err:#}").contains("exactly one adoptable skill"));
    }
}
