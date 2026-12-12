use super::*;
use crate::core::{
    project_scanner::AgentSkillConfig, skill_store::SkillRecord, test_support::sample_managed_skill,
};
use std::os::unix::fs::{symlink, PermissionsExt};

fn write(root: &Path, path: &str, data: &str) {
    let file = root.join(path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, data).unwrap();
}

fn fixture(tmp: &Path) -> Result<(Session, Draft)> {
    fs::create_dir_all(tmp)?;
    let tmp = tmp.canonicalize()?;
    let root = tmp.join("main checkout");
    fs::create_dir_all(&root)?;
    git(&root, &["init", "-b", "main"])?;
    git(&root, &["config", "user.name", "Skill PR Tests"])?;
    git(&root, &["config", "user.email", "test@example.invalid"])?;
    git(&root, &["config", "commit.gpgsign", "false"])?;
    write(&root, "sub/.agents/skills/first/SKILL.md", "old\n");
    write(&root, "sub/.agents/skills/first/removed.md", "obsolete\n");
    write(&root, "readme", "base");
    git(&root, &["add", "."])?;
    git(&root, &["commit", "-m", "base"])?;
    let directory = tmp.join("drafts");
    let session = Session {
        project: root.join("sub"),
        root,
        directory: directory.clone(),
        record: directory.join("draft.json"),
    };
    let id = Uuid::new_v4();
    let draft = Draft {
        id,
        path: directory.join(id.to_string()),
        project: session.project.clone(),
        remote: "origin".into(),
        repository: "owner/project".into(),
        base: "main".into(),
        branch: format!("skills/{id}"),
        skills: vec!["first".into(), "second".into()],
        agents: vec!["claude".into()],
        phase: Phase::Checkout,
        base_commit: String::new(),
        tree: String::new(),
        commit: String::new(),
        title: "Batch".into(),
        changes: vec![],
        url: None,
    };
    session.save(&draft)?;
    Ok((session, draft))
}

fn configs() -> Vec<AgentSkillConfig> {
    vec![AgentSkillConfig {
        key: "claude".into(),
        display_name: "Claude".into(),
        relative_skills_dir: ".claude/skills".into(),
    }]
}

fn library(tmp: &Path, names: &[String]) -> Vec<SkillRecord> {
    names
        .iter()
        .map(|name| {
            let dir = tmp.join("library").join(name);
            write(&dir, "SKILL.md", "new\n");
            let mut skill = sample_managed_skill(dir.to_string_lossy().into(), None, 0);
            skill.id = name.clone();
            skill
        })
        .collect()
}

fn snapshot(path: &Path) -> Result<Vec<String>> {
    [
        &["rev-parse", "HEAD"][..],
        &["branch", "--show-current"],
        &["diff"],
        &["diff", "--cached"],
        &["status", "--porcelain"],
        &["show-ref"],
    ]
    .iter()
    .map(|args| git(path, args))
    .collect()
}

#[test]
fn isolated_batch_and_hook_recovery() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let (s, mut d) = fixture(tmp.path())?;
    let other = tmp.path().join("T3");
    git(&s.root, &["worktree", "add", "-b", "topic", utf8(&other)?])?;
    for root in [&s.root, &other] {
        write(root, "readme", "staged");
        git(root, &["add", "readme"])?;
        write(root, "readme", "unstaged");
    }
    fs::create_dir_all(s.project.join(".claude/skills"))?;
    symlink(
        tmp.path().join("library/first"),
        s.project.join(".claude/skills/first"),
    )?;
    let before = (snapshot(&s.root)?, snapshot(&other)?);
    let target = publish::Target::local(&s.root);
    s.checkout(&mut d, &target)?;
    let skills = library(tmp.path(), &d.skills);
    s.build_tree(&mut d, &skills, &configs())?;
    assert_eq!(d.changes.len(), 2);
    assert!(d.changes[0].replace && !d.changes[1].replace);
    assert!(d.changes[0].diff.contains("-obsolete"));
    assert_eq!(d.changes[0].warnings, ["sub/.claude/skills/first"]);
    assert!(clean(&d.path)?);
    d.phase = Phase::Committing;
    s.save(&d)?;
    let hook = s.root.join(".git/hooks/pre-commit");
    fs::write(&hook, "#!/bin/sh\ntest -f ../ready\n")?;
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755))?;
    assert!(s.commit(&mut d).is_err());
    let mut d = s.load()?.unwrap();
    write(&s.directory, "ready", "");
    s.commit(&mut d)?;
    assert_eq!(
        git(&d.path, &["show", "HEAD:sub/.agents/skills/first/SKILL.md"])?,
        "new"
    );
    assert_eq!(
        fs::read_link(d.path.join("sub/.claude/skills/second"))?,
        Path::new("../../.agents/skills/second")
    );
    s.cleanup(&d)?;
    assert!(!d.path.exists());
    assert_eq!(before, (snapshot(&s.root)?, snapshot(&other)?));
    Ok(())
}

#[test]
fn rejects_external_links_and_preserves_surprise_edits() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let (s, mut d) = fixture(tmp.path())?;
    s.checkout(&mut d, &publish::Target::local(&s.root))?;
    let skills = library(tmp.path(), &d.skills);
    symlink(s.root.join("readme"), tmp.path().join("library/first/link"))?;
    assert!(s.build_tree(&mut d, &skills, &configs()).is_err());
    write(&d.path, "surprise", "keep");
    assert!(s.cleanup(&d).is_err());
    assert_eq!(fs::read_to_string(d.path.join("surprise"))?, "keep");
    Ok(())
}

#[test]
fn retry_after_push_hook_failure_and_lost_pr_response() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let (s, mut d) = fixture(tmp.path())?;
    let target = publish::Target::local(&s.root);
    s.checkout(&mut d, &target)?;
    let skills = library(tmp.path(), &d.skills);
    s.build_tree(&mut d, &skills, &configs())?;
    d.phase = Phase::Review;
    s.save(&d)?;
    let hook = s.root.join(".git/hooks/pre-push");
    fs::write(
        &hook,
        "#!/bin/sh\ntest -f ../ready || { echo missing-dependency >&2; exit 1; }\n",
    )?;
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755))?;
    let cli = s.root.join("fake-gh");
    fs::write(
        &cli,
        r#"#!/bin/sh
cd "$(dirname "$0")"
case "$2" in
list) if test -f pr; then cat pr; else echo '[]'; fi ;;
create)
    echo create >> calls
    tip=$(git rev-parse "$6")
    printf '[{"url":"https://github.com/owner/project/pull/42","headRefName":"%s","headRefOid":"%s","baseRefName":"main","isCrossRepository":false}]' "$6" "$tip" > pr
    echo lost-response >&2
    exit 1 ;;
*) exit 2 ;;
esac
"#,
    )?;
    fs::set_permissions(&cli, fs::Permissions::from_mode(0o755))?;
    let tree = d.tree.clone();
    let publish =
        |draft: &mut Draft| s.publish(draft, &target, &tree, "Test".into(), vec!["first".into()]);
    assert!(publish(&mut d)
        .unwrap_err()
        .to_string()
        .contains("missing-dependency"));
    assert!(target.tip(&s.root, &d.branch)?.is_none());
    write(&s.directory, "ready", "");
    let _host = crate::core::test_support::test_repo();
    let holder = ProjectUpdateLock::try_acquire(&s.record)?.unwrap();
    let mut resumed = s.load()?.unwrap();
    let error = std::thread::scope(|scope| {
        let competing =
            scope.spawn(|| ProjectUpdateLock::try_acquire(&s.record).unwrap().is_none());
        let error = publish(&mut resumed).unwrap_err();
        assert!(competing.join().unwrap());
        error
    });
    drop(holder);
    let _retry = ProjectUpdateLock::try_acquire(&s.record)?.unwrap();
    ensure!(format!("{error:#}").contains("lost-response"), "{error:#}");
    assert_eq!(target.tip(&s.root, &d.branch)?, Some(d.commit));
    let mut resumed = s.load()?.unwrap();
    publish(&mut resumed)?;
    assert_eq!(
        resumed.url.as_deref(),
        Some("https://github.com/owner/project/pull/42")
    );
    assert_eq!(fs::read_to_string(s.root.join("calls"))?, "create\n");
    s.cleanup(&resumed)
}

#[test]
fn preview_then_discard_leaves_no_draft_or_new_local_refs() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    for count in [1, 10] {
        let path = tmp.path().join(count.to_string());
        let (s, mut d) = fixture(&path)?;
        d.skills = (0..count).map(|i| format!("example-{i}")).collect();
        let skills = library(&path, &d.skills);
        let before = snapshot(&s.root)?;
        let started = std::time::Instant::now();
        s.checkout(&mut d, &publish::Target::local(&s.root))?;
        s.build_tree(&mut d, &skills, &configs())?;
        s.save(&d)?;
        let elapsed = started.elapsed();
        let bytes = walkdir::WalkDir::new(&s.directory)
            .into_iter()
            .map(|e| e.unwrap().metadata().unwrap().len())
            .sum::<u64>();
        eprintln!("{count} skills: {elapsed:?}, {bytes} draft bytes");
        assert_eq!(d.changes.len(), count);
        s.cleanup(&d)?;
        assert!(!d.path.exists() && !s.record.exists());
        assert_eq!(snapshot(&s.root)?, before);
    }
    Ok(())
}

#[test]
fn moved_base_requires_fresh_review_and_an_identical_batch_has_no_changes() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let (s, mut d) = fixture(tmp.path())?;
    let target = publish::Target::local(&s.root);
    let skills = library(tmp.path(), &d.skills);
    s.checkout(&mut d, &target)?;
    s.build_tree(&mut d, &skills, &configs())?;
    d.phase = Phase::Review;
    let reviewed = d.tree.clone();
    git(
        &s.root,
        &["commit", "--allow-empty", "-m", "another change"],
    )?;
    let error = s
        .publish(
            &mut d,
            &target,
            &reviewed,
            "Test".into(),
            vec!["first".into()],
        )
        .unwrap_err();
    ensure!(error.to_string().contains("Base changed"), "{error:#}");
    assert!(target.tip(&s.root, &d.branch)?.is_none());
    s.checkout(&mut d, &target)?;
    s.build_tree(&mut d, &skills, &configs())?;
    assert_eq!(d.changes.len(), 2);
    git(&s.root, &["read-tree", "-m", "-u", "HEAD", &d.tree])?;
    git(&s.root, &["commit", "-m", "skills already merged"])?;
    s.checkout(&mut d, &target)?;
    s.build_tree(&mut d, &skills, &configs())?;
    assert!(d.changes.is_empty());
    s.cleanup(&d)
}

#[test]
fn rejects_split_repositories_and_ambiguous_push_urls() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let (s, _) = fixture(tmp.path())?;
    let repo = Repo::new(&s.project, vec![])?;
    git(
        &s.root,
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/acme/project.git",
        ],
    )?;
    git(
        &s.root,
        &[
            "remote",
            "set-url",
            "--push",
            "origin",
            "git@github.com:acme/project.git",
        ],
    )?;
    assert_eq!(
        publish::Target::resolve(&repo, &s.root, "origin")?.repository,
        "acme/project"
    );
    git(
        &s.root,
        &[
            "remote",
            "set-url",
            "--push",
            "origin",
            "git@github.com:other/project.git",
        ],
    )?;
    assert!(publish::Target::resolve(&repo, &s.root, "origin").is_err());
    git(
        &s.root,
        &[
            "remote",
            "set-url",
            "--add",
            "--push",
            "origin",
            "git@github.com:acme/project.git",
        ],
    )?;
    assert!(publish::Target::resolve(&repo, &s.root, "origin").is_err());
    Ok(())
}
