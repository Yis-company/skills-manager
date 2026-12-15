use super::*;

pub(super) struct Target {
    pub repository: String,
    fetch: String,
    push: String,
    cli: PathBuf,
}

impl Target {
    fn gh(&self, args: &[&str]) -> Result<String> {
        output(
            Command::new(&self.cli)
                .env("GH_HOST", "github.com")
                .env("GH_PROMPT_DISABLED", "1")
                .args(args),
        )
        .context("Check GitHub CLI installation and authentication on this host")
    }

    pub fn resolve(repo: &Repo, root: &Path, remote: &str) -> Result<Self> {
        let push = repo.push_url_at(root, remote)?;
        let fetch = git(root, &["remote", "get-url", "--all", remote])?;
        let repository = github::github_repository(&push)?;
        ensure!(
            github::github_repository(&fetch)? == repository,
            "Fetch and push must use the same GitHub repository"
        );
        Ok(Self {
            repository,
            fetch,
            push,
            cli: "gh".into(),
        })
    }

    pub fn default_branch(&self) -> Result<String> {
        let metadata: Value = serde_json::from_str(&self.gh(&[
            "api",
            "--hostname",
            "github.com",
            &format!("repos/{}", self.repository),
        ])?)?;
        ensure!(
            metadata["permissions"]["push"] == true,
            "GitHub write access required"
        );
        Ok(metadata["default_branch"]
            .as_str()
            .context("No default branch")?
            .to_owned())
    }

    pub(super) fn tip(&self, root: &Path, branch: &str) -> Result<Option<String>> {
        let reference = format!("refs/heads/{branch}");
        let line = git(root, &["ls-remote", "--refs", &self.fetch, &reference])?;
        if line.is_empty() {
            return Ok(None);
        }
        let (oid, name) = line.split_once('\t').context("Invalid remote response")?;
        ensure!(
            name == reference && oid.len() >= 40 && oid.bytes().all(|b| b.is_ascii_hexdigit()),
            "Unexpected remote reference"
        );
        Ok(Some(oid.to_owned()))
    }

    pub fn fetch(&self, root: &Path, base: &str) -> Result<String> {
        let oid = self
            .tip(root, base)?
            .context("Default branch unavailable")?;
        git(
            root,
            &[
                "fetch",
                "--no-tags",
                "--no-write-fetch-head",
                "--no-recurse-submodules",
                "--no-auto-maintenance",
                &self.fetch,
                &oid,
            ],
        )?;
        Ok(oid)
    }

    pub(super) fn check_push(&self, d: &Draft) -> Result<()> {
        // Probe the receive endpoint from the detached checkout, never from
        // the saved project. Dry runs use the same credentials and hooks.
        git(
            &d.path,
            &[
                "push",
                "--dry-run",
                "--no-follow-tags",
                "--recurse-submodules=no",
                &self.push,
                &format!("{}:refs/heads/{}", d.base_commit, d.branch),
            ],
        )?;
        Ok(())
    }

    pub(super) fn existing(&self, d: &Draft) -> Result<Option<String>> {
        let rows: Vec<Value> = serde_json::from_str(&self.gh(&[
            "pr",
            "list",
            "--repo",
            &format!("github.com/{}", self.repository),
            "--state",
            "all",
            "--head",
            &d.branch,
            "--limit",
            "2",
            "--json",
            "url,headRefName,headRefOid,baseRefName,isCrossRepository",
        ])?)?;
        let Some(row) = rows.first() else {
            return Ok(None);
        };
        let url = row["url"].as_str().context("Missing pull request URL")?;
        ensure!(
            rows.len() == 1
                && row["headRefName"] == d.branch
                && row["baseRefName"] == d.base
                && row["headRefOid"] == d.commit
                && row["isCrossRepository"] == false
                && github::valid_pr_url(url, &self.repository),
            "Unexpected pull request. Inspect the branch on GitHub."
        );
        Ok(Some(url.to_owned()))
    }

    fn create(&self, d: &Draft) -> Result<String> {
        let summary = d
            .changes
            .iter()
            .map(|c| format!("- {}", c.name))
            .collect::<Vec<_>>()
            .join("\n");
        let url = self.gh(&[
            "pr",
            "create",
            "--repo",
            &format!("github.com/{}", self.repository),
            "--head",
            &d.branch,
            "--base",
            &d.base,
            "--title",
            &d.title,
            "--body",
            &summary,
        ])?;
        ensure!(
            github::valid_pr_url(&url, &self.repository),
            "Cannot confirm PR. Retry to check GitHub."
        );
        Ok(url)
    }
}

impl Session {
    pub(super) fn publish(
        &self,
        d: &mut Draft,
        target: &Target,
        tree: &str,
        title: String,
        replace: Vec<String>,
    ) -> Result<()> {
        ensure!(
            d.tree == tree && !d.changes.is_empty() && !tree.is_empty(),
            "Refresh the review first"
        );
        ensure!(
            d.changes
                .iter()
                .all(|c| !c.replace || replace.contains(&c.id)),
            "Confirm replacements first"
        );
        ensure!(
            !title.trim().is_empty() && title.len() <= 256,
            "Enter a title up to 256 bytes"
        );
        // A new review has never pushed. The create-only lease handles a
        // branch race. Only interrupted publication needs a prior lookup.
        let tip = if matches!(d.phase, Phase::Pushing | Phase::Creating) {
            if let Some(url) = target.existing(d)? {
                return self.finish(d, url);
            }
            target.tip(&d.path, &d.branch)?
        } else {
            None
        };
        ensure!(
            tip.is_none() || tip.as_ref() == Some(&d.commit),
            "Unexpected remote branch"
        );
        if tip.is_none() {
            ensure!(
                d.phase != Phase::Creating,
                "Pushed branch no longer exists. Check GitHub."
            );
            if target.tip(&d.path, &d.base)?.as_ref() != Some(&d.base_commit) {
                bail!("Base changed. Refresh the review before publishing.");
            }
            if d.phase == Phase::Review {
                ensure!(
                    clean(&d.path)? && git(&d.path, &["rev-parse", "HEAD"])? == d.base_commit,
                    "Draft changed"
                );
                d.title = title;
                d.phase = Phase::Committing;
                self.save(d)?;
            }
            if d.phase == Phase::Committing {
                self.commit(d)?;
            }
            ensure!(
                d.phase == Phase::Pushing && git(&d.path, &["rev-parse", "HEAD"])? == d.commit,
                "Unexpected draft commit"
            );
            verify_commit(d)?;
            ensure!(
                target.tip(&d.path, &d.base)?.as_ref() == Some(&d.base_commit),
                "Base changed. Review again."
            );
            // An empty expected value makes this a create-only push, even if a
            // competing writer creates the branch after the remote check.
            let reference = format!("refs/heads/{}", d.branch);
            git(
                &d.path,
                &[
                    "push",
                    "--no-follow-tags",
                    "--recurse-submodules=no",
                    &format!("--force-with-lease={reference}:"),
                    &target.push,
                    &format!("{}:{reference}", d.commit),
                ],
            )?;
        }
        d.phase = Phase::Creating;
        self.save(d)?;
        if let Some(url) = target.existing(d)? {
            return self.finish(d, url);
        }
        ensure!(
            target.tip(&d.path, &d.branch)?.as_ref() == Some(&d.commit),
            "Cannot verify pushed branch"
        );
        ensure!(
            target.tip(&d.path, &d.base)?.as_ref() == Some(&d.base_commit),
            "Base changed after push. Inspect the branch or discard the local draft and start fresh."
        );
        let url = target.create(d)?;
        self.finish(d, url)
    }

    pub(super) fn commit(&self, d: &mut Draft) -> Result<()> {
        if git(&d.path, &["rev-parse", "HEAD"])? == d.base_commit {
            if git(&d.path, &["write-tree"])? != d.tree {
                ensure!(clean(&d.path)?, "Unexpected edits in draft. Review again.");
                git(&d.path, &["read-tree", "-m", "-u", &d.base_commit, &d.tree])?;
            }
            ensure!(
                git(&d.path, &["write-tree"])? == d.tree
                    && git(&d.path, &["diff", "--name-only"])?.is_empty(),
                "Draft changed. Review again."
            );
            git(&d.path, &["commit", "-m", &d.title])?;
        }
        verify_commit(d)?;
        d.commit = git(&d.path, &["rev-parse", "HEAD"])?;
        d.phase = Phase::Pushing;
        self.save(d)
    }

    pub(super) fn finish(&self, d: &mut Draft, url: String) -> Result<()> {
        d.url = Some(url);
        d.phase = Phase::Done;
        self.save(d)
    }
}

fn verify_commit(d: &Draft) -> Result<()> {
    ensure!(
        git(&d.path, &["show", "-s", "--format=%P %T", "HEAD"])?
            == format!("{} {}", d.base_commit, d.tree)
            && clean(&d.path)?,
        "A hook or external edit changed the reviewed commit. Inspect the draft before continuing."
    );
    Ok(())
}

#[cfg(all(test, unix))]
impl Target {
    pub(super) fn local(path: &Path) -> Self {
        let url = path.to_string_lossy().into_owned();
        Self {
            repository: "owner/project".into(),
            fetch: url.clone(),
            push: url,
            cli: path.join("fake-gh"),
        }
    }
}
