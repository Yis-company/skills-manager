//! A skill PR owns a detached checkout and a durable draft on the project's host.
//! The saved checkout supplies repository identity and read-only pull warnings.
mod preview;
mod publish;

use super::{github, Repo};
use crate::core::{
    central_repo,
    error::AppError,
    host::HostCtx,
    project_update_lock::ProjectUpdateLock,
    resource_store::{atomic_write, reject_symlinks},
};
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use uuid::Uuid;

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Request {
    Status,
    Prepare {
        remote: String,
        skills: Vec<String>,
        agents: Vec<String>,
    },
    Review {
        id: Uuid,
        skills: Vec<String>,
    },
    Publish {
        id: Uuid,
        tree: String,
        base_commit: String,
        title: String,
        replace: Vec<String>,
    },
    Discard {
        id: Uuid,
    },
}

#[derive(Serialize, Deserialize)]
struct Draft {
    id: Uuid,
    project: PathBuf,
    path: PathBuf,
    remote: String,
    repository: String,
    base: String,
    branch: String,
    skills: Vec<String>,
    agents: Vec<String>,
    phase: Phase,
    base_commit: String,
    tree: String,
    commit: String,
    title: String,
    changes: Vec<preview::Change>,
    url: Option<String>,
}

#[derive(Serialize, Deserialize, PartialEq, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Checkout,
    Preparing,
    Review,
    Committing,
    Pushing,
    Creating,
    Done,
}

struct Session {
    root: PathBuf,
    project: PathBuf,
    directory: PathBuf,
    record: PathBuf,
}

pub fn dispatch(ctx: &HostCtx, project_id: &str, request: Request) -> Result<Value, AppError> {
    run(ctx, project_id, request).map_err(|e| AppError::git(format!("{e:#}")))
}

fn run(ctx: &HostCtx, project_id: &str, request: Request) -> Result<Value> {
    let project = ctx
        .store
        .get_project_by_id(project_id)?
        .context("Project not found")?;
    ensure!(
        project.workspace_type != "linked",
        "Choose a standard project"
    );
    let repo = Repo::new(&project.path, vec![])?;
    let root = repo.require_root()?;
    let directory = central_repo::base_dir().canonicalize()?.join("skill-pr");
    reject_symlinks(&directory)?;
    let worktrees = git(&root, &["worktree", "list", "--porcelain", "-z"])?;
    ensure!(
        !worktrees
            .split('\0')
            .filter_map(|line| line.strip_prefix("worktree "))
            .any(|p| directory.starts_with(p)),
        "The draft directory must be outside the repository"
    );
    let record = directory.join(format!("{}.json", hex::encode(project_id)));
    let _guard = ProjectUpdateLock::try_acquire(&record)?
        .context("In progress on this host. Refresh to resume.")?;
    let session = Session {
        root,
        project: repo.project_path.clone(),
        directory,
        record,
    };
    let mut existing = session.load()?;
    if matches!(request, Request::Status) {
        if let Some(draft) = existing.as_mut() {
            if matches!(draft.phase, Phase::Pushing | Phase::Creating) {
                // A disconnected publisher may already have completed on GitHub.
                // Keep the draft accessible even when the network is down.
                if let Err(error) = session.reconcile(draft, &repo) {
                    return Ok(json!({"draft":draft,"notice":format!("{error:#}")}));
                }
            }
            if draft.phase == Phase::Done {
                if let Err(error) = session.cleanup(draft) {
                    return Ok(json!({"draft":draft,"notice":format!("{error:#}")}));
                }
            }
        }
        let remotes = git(&session.root, &["remote"])?;
        return Ok(json!({"remotes":remotes.lines().collect::<Vec<_>>(),"draft":existing}));
    }
    if let Request::Prepare {
        remote,
        skills,
        agents,
    } = request
    {
        ensure!(
            existing.is_none(),
            "Resume or discard the current draft first"
        );
        ensure!(
            !skills.is_empty() && skills.len() <= 100 && !agents.is_empty() && agents.len() <= 100,
            "Choose 1–100 skills and agents"
        );
        let target = publish::Target::resolve(&repo, &session.root, &remote)?;
        let id = Uuid::new_v4();
        let mut draft = Draft {
            id,
            path: session.directory.join(id.to_string()),
            project: session.project.clone(),
            branch: format!("skills/{id}"),
            base: target.default_branch()?,
            repository: target.repository.clone(),
            remote,
            skills,
            agents,
            phase: Phase::Checkout,
            base_commit: String::new(),
            tree: String::new(),
            commit: String::new(),
            changes: vec![],
            title: String::new(),
            url: None,
        };
        session.save(&draft)?;
        session.checkout(&mut draft, &target)?;
        session.review(ctx, &project, &mut draft)?;
        return Ok(json!({"draft":draft}));
    }
    let draft = existing
        .as_mut()
        .context("Draft no longer exists. Refresh.")?;
    match request {
        Request::Discard { id } if id == draft.id => {
            session.cleanup(draft)?;
            return Ok(json!({"draft":null}));
        }
        Request::Review { id, skills } if id == draft.id => {
            ensure!(
                !matches!(draft.phase, Phase::Creating | Phase::Done),
                "Resume publishing or discard this draft"
            );
            ensure!(
                !skills.is_empty()
                    && skills.len() <= draft.skills.len()
                    && skills.iter().all(|s| draft.skills.contains(s)),
                "Invalid selection"
            );
            let target = publish::Target::resolve(&repo, &session.root, &draft.remote)?;
            ensure!(target.repository == draft.repository, "Remote changed");
            if matches!(draft.phase, Phase::Pushing | Phase::Committing) {
                session.check_owner(draft)?;
                ensure!(
                    target.existing(draft)?.is_none()
                        && target.tip(&draft.path, &draft.branch)?.is_none(),
                    "Already published. Resume to check the branch."
                );
                session.unstage_review(draft)?;
                ensure!(
                    clean(&draft.path)?,
                    "Unexpected edits in draft. Inspect before refreshing."
                );
            }
            draft.skills = skills;
            session.checkout(draft, &target)?;
            session.review(ctx, &project, draft)?;
        }
        Request::Publish {
            id,
            tree,
            base_commit,
            title,
            replace,
        } if id == draft.id => {
            ensure!(
                draft.base_commit == base_commit,
                "The base changed. Refresh the review."
            );
            if draft.url.is_none() {
                session.check_owner(draft)?;
                let target = publish::Target::resolve(&repo, &session.root, &draft.remote)?;
                ensure!(target.repository == draft.repository, "Remote changed");
                session.publish(draft, &target, &tree, title, replace)?;
            }
            session.cleanup(draft)?;
        }
        _ => bail!("Draft changed. Refresh before continuing."),
    }
    Ok(json!({"draft":draft}))
}

impl Session {
    fn reconcile(&self, d: &mut Draft, repo: &Repo) -> Result<()> {
        self.check_owner(d)?;
        let target = publish::Target::resolve(repo, &self.root, &d.remote)?;
        ensure!(target.repository == d.repository, "Remote changed");
        if let Some(url) = target.existing(d)? {
            return self.finish(d, url);
        }
        if let Some(tip) = target.tip(&d.path, &d.branch)? {
            ensure!(tip == d.commit, "Unexpected remote branch");
            d.phase = Phase::Creating;
            self.save(d)?;
            ensure!(
                target.tip(&d.path, &d.base)?.as_ref() == Some(&d.base_commit),
                "Base changed after push. Inspect the branch or discard the local draft."
            );
        } else {
            ensure!(
                d.phase != Phase::Creating,
                "Cannot find the pushed branch. Check GitHub."
            );
        }
        Ok(())
    }

    fn save(&self, d: &Draft) -> Result<()> {
        atomic_write(&self.record, &serde_json::to_vec(d)?)
    }

    fn load(&self) -> Result<Option<Draft>> {
        if !self.record.try_exists()? {
            return Ok(None);
        }
        reject_symlinks(&self.record)?;
        let d: Draft = serde_json::from_slice(&fs::read(&self.record)?)?;
        ensure!(
            d.project == self.project && d.path == self.directory.join(d.id.to_string()),
            "Draft belongs to another checkout"
        );
        Ok(Some(d))
    }

    fn check_owner(&self, d: &Draft) -> Result<()> {
        reject_symlinks(&d.path.join(".git"))?;
        ensure!(
            d.path.join(".git").is_file()
                && Path::new(&git(&d.path, &["rev-parse", "--show-toplevel"])?).canonicalize()?
                    == d.path,
            "Draft checkout changed"
        );
        let common = |p: &Path| -> Result<PathBuf> {
            Ok(Path::new(&git(
                p,
                &["rev-parse", "--path-format=absolute", "--git-common-dir"],
            )?)
            .canonicalize()?)
        };
        ensure!(
            common(&self.root)? == common(&d.path)?
                && git(&d.path, &["rev-parse", "--abbrev-ref", "HEAD"])? == "HEAD",
            "Draft repository or branch changed"
        );
        Ok(())
    }

    fn checkout(&self, d: &mut Draft, target: &publish::Target) -> Result<()> {
        let base = target.fetch(&self.root, &d.base)?;
        if !d.path.try_exists()? {
            ensure!(d.phase == Phase::Checkout, "Draft worktree missing");
            d.base_commit = base.clone();
            self.save(d)?;
            git(
                &self.root,
                &[
                    "worktree",
                    "add",
                    "--detach",
                    "--no-checkout",
                    utf8(&d.path)?,
                    &base,
                ],
            )?;
        }
        self.check_owner(d)?;
        if d.phase == Phase::Checkout || d.base_commit != base || !d.commit.is_empty() {
            if d.phase != Phase::Checkout {
                ensure!(clean(&d.path)?, "Unexpected edits in draft");
            }
            d.phase = Phase::Checkout;
            d.base_commit = base.clone();
            self.save(d)?;
            git(&d.path, &["checkout", "--detach", &base])?;
        }
        ensure!(
            git(&d.path, &["rev-parse", "HEAD"])? == base && clean(&d.path)?,
            "Unexpected changes in draft checkout"
        );
        if d.phase == Phase::Checkout {
            target.check_push(d)?;
        }
        d.phase = Phase::Preparing;
        d.commit.clear();
        d.changes.clear();
        d.tree.clear();
        self.save(d)
    }

    fn unstage_review(&self, d: &Draft) -> Result<()> {
        if d.phase == Phase::Committing
            && git(&d.path, &["rev-parse", "HEAD"])? == d.base_commit
            && git(&d.path, &["write-tree"])? == d.tree
        {
            git(&d.path, &["read-tree", "-m", "-u", &d.tree, &d.base_commit])?;
        }
        Ok(())
    }

    fn cleanup(&self, d: &Draft) -> Result<()> {
        if d.path.try_exists()? {
            self.check_owner(d)?;
            let head = git(&d.path, &["rev-parse", "HEAD"])?;
            ensure!(
                head == d.base_commit || head == d.commit,
                "Unexpected commit. Inspect the draft before cleanup."
            );
            self.unstage_review(d)?;
            ensure!(
                clean(&d.path)?,
                "Unexpected edits preserved. Inspect the draft before cleanup."
            );
            git(&self.root, &["worktree", "remove", utf8(&d.path)?])?;
        }
        fs::remove_file(&self.record)?;
        Ok(())
    }
}

fn clean(path: &Path) -> Result<bool> {
    Ok(git(path, &["status", "--porcelain", "--untracked-files=normal"])?.is_empty())
}

fn utf8(p: &Path) -> Result<&str> {
    p.to_str().context("Path is not UTF-8")
}

fn command(root: &Path) -> Command {
    let mut cmd = Command::new("git");
    for key in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_COMMON_DIR",
        "GIT_INDEX_FILE",
    ] {
        cmd.env_remove(key);
    }
    cmd.current_dir(root)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes")
        .env("GCM_INTERACTIVE", "never")
        .env("GIT_LITERAL_PATHSPECS", "1");
    cmd
}

fn output(cmd: &mut Command) -> Result<String> {
    let out = cmd.output()?;
    if !out.status.success() {
        let detail = super::redact_text(&String::from_utf8_lossy(&out.stderr));
        bail!(
            "{} failed ({}). {detail}",
            cmd.get_program().to_string_lossy(),
            out.status
        );
    }
    Ok(String::from_utf8(out.stdout)?.trim_end().to_owned())
}
fn git(root: &Path, args: &[&str]) -> Result<String> {
    output(command(root).args(args))
}

#[cfg(all(test, unix))]
mod tests;
