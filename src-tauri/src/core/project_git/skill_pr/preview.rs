use super::*;
use crate::{
    commands::projects::{agent_skill_configs, available_agent_keys},
    core::{
        project_deploy,
        project_scanner::{AgentSkillConfig, VENDORED_SKILLS_DIR},
        resource_store::safe_relative,
        skill_store::{ProjectRecord, SkillRecord},
        sync_engine,
    },
};
use std::{
    collections::{HashMap, HashSet},
    io::Read,
    process::Stdio,
};
use walkdir::WalkDir;

#[derive(Serialize, Deserialize)]
pub(super) struct Change {
    pub id: String,
    pub name: String,
    pub replace: bool,
    pub diff: String,
    pub warnings: Vec<String>,
}

impl Session {
    pub(super) fn review(
        &self,
        ctx: &HostCtx,
        project: &ProjectRecord,
        d: &mut Draft,
    ) -> Result<()> {
        let agents = available_agent_keys(&ctx.store, project);
        ensure!(
            d.agents.iter().all(|a| agents.contains(a)),
            "An agent is no longer available"
        );
        let ids = d.skills.iter().map(String::as_str).collect::<Vec<_>>();
        let skills = ctx.store.get_skills_by_ids(&ids)?;
        ensure!(skills.len() == ids.len(), "Library selection changed");
        self.build_tree(d, &skills, &agent_skill_configs(&ctx.store))?;
        d.phase = Phase::Review;
        self.save(d)
    }

    // Build the proposed tree without changing even the draft checkout. Only the
    // selected paths are read from the overlay. Git keeps all other base entries.
    pub(super) fn build_tree(
        &self,
        d: &mut Draft,
        skills: &[SkillRecord],
        configs: &[AgentSkillConfig],
    ) -> Result<()> {
        let temp = tempfile::tempdir_in(&self.directory)?;
        let overlay = temp.path().join("files");
        let prefix = self.project.strip_prefix(&self.root)?;
        let project = overlay.join(prefix);
        fs::create_dir_all(&project)?;
        let mut paths = HashMap::new();
        let mut groups = Vec::new();
        let mut names = HashSet::new();
        let mut budget = 8 * 1024 * 1024;
        let mut dirs = vec![VENDORED_SKILLS_DIR];
        for key in &d.agents {
            let config = configs
                .iter()
                .find(|c| c.key == *key)
                .context("Unknown agent")?;
            if !project_deploy::is_vendored_dir(&config.relative_skills_dir) {
                dirs.push(&config.relative_skills_dir);
            }
        }
        for skill in skills {
            let source = Path::new(&skill.central_path);
            let name = sync_engine::target_dir_name(source, &skill.name);
            ensure!(
                names.insert(name.to_lowercase()),
                "Duplicate destination: {name}"
            );
            let mut warnings = vec![];
            let mut replace = false;
            for dir in &dirs {
                let relative = safe_relative(&format!("{dir}/{name}"))?;
                ensure!(
                    !relative.iter().any(|c| c.eq_ignore_ascii_case(".git")),
                    "Invalid Git path"
                );
                let path = prefix.join(&relative);
                let base = d.path.join(&path);
                reject_symlinks(base.parent().context("Invalid path")?)?;
                let disabled = d
                    .path
                    .join(prefix)
                    .join(format!("{dir}-disabled"))
                    .join(&name);
                reject_symlinks(disabled.parent().context("Invalid path")?)?;
                ensure!(
                    fs::symlink_metadata(&disabled).is_err(),
                    "Disabled skill collision: {name}"
                );
                if let Ok(meta) = fs::symlink_metadata(&base) {
                    ensure!(
                        meta.is_dir() || meta.is_symlink(),
                        "File collision: {}",
                        path.display()
                    );
                    if meta.is_dir() {
                        ensure!(
                            base.join("SKILL.md").is_file(),
                            "Unrelated directory: {}",
                            path.display()
                        );
                    }
                    replace = true;
                }
                let local = self.root.join(&path);
                if reject_symlinks(&local).is_err() || (local.exists() && !base.exists()) {
                    warnings.push(utf8(&path)?.to_owned());
                }
                ensure!(
                    paths.insert(path, groups.len()).is_none(),
                    "Overlapping skill paths"
                );
            }
            ensure!(
                source.join("SKILL.md").is_file(),
                "Missing SKILL.md for {name}"
            );
            // Reject external content before the copy routine can follow a link.
            for entry in WalkDir::new(source)
                .follow_root_links(false)
                .into_iter()
                .filter_entry(|e| e.file_name() != ".git")
            {
                let entry = entry?;
                ensure!(
                    entry.file_type().is_file() || entry.file_type().is_dir(),
                    "Unsupported file or link: {}",
                    entry.path().display()
                );
                budget -= entry.metadata()?.len() as i64;
                ensure!(budget >= 0, "Batch exceeds 8 MiB. Select fewer skills.");
            }
            let failures =
                project_deploy::deploy_copy_mode(&project, configs, source, &name, &d.agents)?;
            if let Some(failure) = failures.first() {
                bail!("{}", failure.error)
            }
            groups.push(Change {
                id: skill.id.clone(),
                name,
                replace,
                diff: String::new(),
                warnings,
            });
        }
        // Reading status normally refreshes the saved index. Disable optional
        // locks so the warning pass cannot write it, even with staged edits.
        let local = command(&self.root)
            .args([
                "--no-optional-locks",
                "status",
                "--porcelain",
                "--no-renames",
                "-z",
                "--",
            ])
            .args(paths.keys())
            .output()?;
        if local.status.success() {
            for entry in std::str::from_utf8(&local.stdout)?.split_terminator('\0') {
                let name = entry.get(3..).context("Invalid status entry")?;
                if let Some((dir, index)) = Path::new(name)
                    .ancestors()
                    .find_map(|p| paths.get_key_value(p))
                {
                    let warnings = &mut groups[*index].warnings;
                    let path = utf8(dir)?.to_owned();
                    if !warnings.contains(&path) {
                        warnings.push(path);
                    }
                }
            }
        }
        let index = temp.path().join("index");
        let staged = || {
            let mut cmd = command(&overlay);
            cmd.env("GIT_INDEX_FILE", &index)
                .env("GIT_WORK_TREE", &overlay)
                .env("GIT_DIR", d.path.join(".git"));
            cmd
        };
        output(staged().args(["read-tree", &d.base_commit]))?;
        output(staged().args(["add", "-A", "--"]).args(paths.keys()))?;
        ensure!(
            output(staged().args(["ls-files", "--others", "--", "."]))?.is_empty(),
            "Some skill files were ignored. Review ignore rules."
        );
        d.tree = output(staged().arg("write-tree"))?;
        // A single patch and NUL-separated names keep Git calls independent of batch size.
        let names = git(
            &d.path,
            &[
                "diff",
                "--name-only",
                "--no-renames",
                "-z",
                &d.base_commit,
                &d.tree,
            ],
        )?;
        let mut child = command(&d.path)
            .args([
                "diff",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
                "--no-renames",
                &d.base_commit,
                &d.tree,
                "--",
            ])
            .stdout(Stdio::piped())
            .spawn()?;
        let mut patch = String::new();
        let limit = 512 * 1024;
        let result = child
            .stdout
            .take()
            .context("Missing diff")?
            .take(limit + 1)
            .read_to_string(&mut patch);
        let status = child.wait()?;
        result.context("Only UTF-8 changes can be reviewed")?;
        ensure!(
            status.success() && patch.len() <= limit as usize,
            "Incomplete diff. Select fewer skills."
        );
        let mut names = names.split_terminator('\0');
        let mut active = None;
        for line in patch.split_inclusive('\n') {
            if line.starts_with("diff --git ") {
                let name = names.next().context("Incomplete file list")?;
                active = Path::new(name)
                    .ancestors()
                    .find_map(|p| paths.get(p).copied());
            }
            ensure!(
                !line.starts_with("Binary files "),
                "Binary changes cannot be reviewed"
            );
            groups[active.context("Unexpected path in draft")?]
                .diff
                .push_str(line);
        }
        ensure!(names.next().is_none(), "Incomplete preview");
        d.changes = groups.into_iter().filter(|c| !c.diff.is_empty()).collect();
        Ok(())
    }
}
