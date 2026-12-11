use super::*;
use crate::commands::projects::add_project_internal;
use crate::core::{central_repo, content_hash};
use std::fs;
use tempfile::{tempdir, TempDir};

struct Fixture {
    _guard: std::sync::MutexGuard<'static, ()>,
    _tmp: TempDir,
    store: SkillStore,
    project_id: String,
    repo: PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        central_repo::set_test_base_dir_override(None);
    }
}

/// A store with one registered project. Path overrides make the named
/// agents count as installed on any machine.
fn fixture(installed_agents: &[&str]) -> Fixture {
    let guard = central_repo::test_base_dir_lock();
    let tmp = tempdir().unwrap();
    central_repo::set_test_base_dir_override(Some(tmp.path().join("center")));
    let store = SkillStore::new(&tmp.path().join("skills.db")).unwrap();
    let overrides: serde_json::Map<String, serde_json::Value> = installed_agents
        .iter()
        .map(|key| {
            let dir = tmp.path().join("global").join(key);
            (
                key.to_string(),
                serde_json::Value::String(dir.to_string_lossy().to_string()),
            )
        })
        .collect();
    store
        .set_setting(
            "custom_tool_paths",
            &serde_json::Value::Object(overrides).to_string(),
        )
        .unwrap();
    let repo = tmp.path().join("repo");
    fs::create_dir_all(&repo).unwrap();
    let project_id = add_project_internal(&store, repo.to_string_lossy().to_string())
        .unwrap()
        .id;
    let repo = dunce::canonicalize(&repo).unwrap();
    Fixture {
        _guard: guard,
        _tmp: tmp,
        store,
        project_id,
        repo,
    }
}

fn write_skill(dir: &Path, name: &str, body: &str) {
    fs::create_dir_all(dir).unwrap();
    fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: test\n---\n{body}\n"),
    )
    .unwrap();
}

/// A library skill in the (test) central skills directory.
fn library_skill(fx: &Fixture, id: &str, dir: &str, body: &str) -> SkillRecord {
    let central = central_repo::skills_dir().join(dir);
    write_skill(&central, dir, body);
    let hash = content_hash::hash_entries(&content_hash::list_content_files(&central));
    let record = SkillRecord {
        id: id.to_string(),
        name: dir.to_string(),
        description: None,
        source_type: "local".to_string(),
        source_ref: None,
        source_ref_resolved: None,
        source_subpath: None,
        source_branch: None,
        source_revision: None,
        remote_revision: None,
        central_path: central.to_string_lossy().to_string(),
        content_hash: Some(hash),
        enabled: true,
        created_at: 0,
        updated_at: 0,
        status: "ok".to_string(),
        update_status: "local_only".to_string(),
        last_checked_at: None,
        last_check_error: None,
    };
    fx.store.insert_skill(&record).unwrap();
    record
}

fn ids(skills: &[&SkillRecord]) -> Vec<String> {
    skills.iter().map(|s| s.id.clone()).collect()
}

/// Compared as paths, not strings: on Windows a conflict path mixes `\` with
/// the `/` of an agent directory such as `.claude/skills`.
fn conflict_paths(err: &AppError) -> Vec<PathBuf> {
    assert_eq!(
        err.kind,
        crate::core::error::ErrorKind::TargetConflict,
        "{err}"
    );
    err.details
        .as_ref()
        .unwrap()
        .conflicts
        .iter()
        .map(|c| PathBuf::from(&c.path))
        .collect()
}

#[test]
fn deploy_plan_creates_then_recognizes_the_same_skill_without_writing_on_plan() {
    let fx = fixture(&["claude_code"]);
    let demo = library_skill(&fx, "s-demo", "demo", "# Demo");
    let target = fx.repo.join(".claude/skills/demo");

    let plan = plan_project_deploy(
        &fx.store,
        &fx.project_id,
        &ids(&[&demo]),
        &["claude_code".into()],
    )
    .unwrap();
    assert_eq!(plan.len(), 1);
    assert_eq!(plan[0].state, ProjectDeployState::Create);
    assert!(
        fs::symlink_metadata(&target).is_err(),
        "planning must not write"
    );

    apply_project_deploy(&fx.store, &plan).unwrap();
    assert!(target.join("SKILL.md").is_file());

    let again = plan_project_deploy(
        &fx.store,
        &fx.project_id,
        &ids(&[&demo]),
        &["claude_code".into()],
    )
    .unwrap();
    assert_eq!(again[0].state, ProjectDeployState::AlreadyDeployed);
    assert_eq!(again[0].sync_status.as_deref(), Some("in_sync"));
}

/// The directory name is taken, but by another library skill's content:
/// deploying must not report it as done, and must not touch it.
#[test]
fn deploy_refuses_a_same_named_directory_that_belongs_to_another_skill() {
    let fx = fixture(&["claude_code"]);
    let demo = library_skill(&fx, "s-demo", "demo", "# Demo");
    let other = library_skill(&fx, "s-other", "other", "# Other");
    let squatter = fx.repo.join(".claude/skills/demo");
    fs::create_dir_all(squatter.parent().unwrap()).unwrap();
    // Byte-identical to `other`, so its unique hash names `other`.
    fs::create_dir_all(&squatter).unwrap();
    fs::copy(
        Path::new(&other.central_path).join("SKILL.md"),
        squatter.join("SKILL.md"),
    )
    .unwrap();
    let before = fs::read_to_string(squatter.join("SKILL.md")).unwrap();

    let plan = plan_project_deploy(
        &fx.store,
        &fx.project_id,
        &ids(&[&demo]),
        &["claude_code".into()],
    )
    .unwrap();
    assert_eq!(plan[0].state, ProjectDeployState::Conflict);
    let err = project_deploy_conflicts(&plan).expect("a conflict");
    assert_eq!(conflict_paths(&err), vec![squatter.clone()]);

    assert_eq!(
        fs::read_to_string(squatter.join("SKILL.md")).unwrap(),
        before
    );
}

/// Review finding 5: two library skills whose directories share a name
/// (`a/demo`, `b/demo`) would both land in `<project>/.claude/skills/demo`.
/// The batch is refused before anything is written.
#[test]
fn deploy_refuses_two_skills_that_land_on_the_same_directory() {
    let fx = fixture(&["claude_code"]);
    let mut skills = Vec::new();
    for (id, group, body) in [("s-a", "a", "# A's demo"), ("s-b", "b", "# B's demo")] {
        let central = central_repo::skills_dir().join(group).join("demo");
        write_skill(&central, "demo", body);
        let mut record = library_skill(&fx, &format!("{id}-tmp"), &format!("{group}-tmp"), body);
        fs::remove_dir_all(&record.central_path).unwrap();
        fx.store.delete_skill(&record.id).unwrap();
        record.id = id.to_string();
        record.name = format!("{group}-demo");
        record.central_path = central.to_string_lossy().to_string();
        fx.store.insert_skill(&record).unwrap();
        skills.push(record);
    }

    let err = plan_project_deploy(
        &fx.store,
        &fx.project_id,
        &ids(&[&skills[0], &skills[1]]),
        &["claude_code".into()],
    )
    .expect_err("two skills on one directory");
    let target = fx.repo.join(".claude/skills/demo");
    assert_eq!(conflict_paths(&err), vec![target.clone()]);
    let reason = &err.details.as_ref().unwrap().conflicts[0].reason;
    assert!(
        reason.contains("a-demo") && reason.contains("b-demo"),
        "{reason}"
    );
    assert!(
        reason.contains(&skills[0].central_path) && reason.contains(&skills[1].central_path),
        "names can coincide, so the library directories are named: {reason}"
    );
    assert!(fs::symlink_metadata(&target).is_err());
}

#[test]
fn deploy_refuses_a_directory_that_is_not_a_skill() {
    let fx = fixture(&["claude_code"]);
    let demo = library_skill(&fx, "s-demo", "demo", "# Demo");
    let squatter = fx.repo.join(".claude/skills/demo");
    fs::create_dir_all(&squatter).unwrap();
    fs::write(squatter.join("notes.txt"), "mine").unwrap();

    let plan = plan_project_deploy(
        &fx.store,
        &fx.project_id,
        &ids(&[&demo]),
        &["claude_code".into()],
    )
    .unwrap();
    assert_eq!(plan[0].state, ProjectDeployState::Conflict);
    assert!(project_deploy_conflicts(&plan).is_some());
}

/// Warp reads `.agents/skills`, whose row is filed under another agent.
/// Naming Warp must reach that directory, from the CLI and the GUI path.
#[test]
fn any_agent_reading_a_shared_directory_can_deploy_into_it() {
    let fx = fixture(&["warp"]);
    let demo = library_skill(&fx, "s-demo", "demo", "# Demo");
    let rep = project_agent_group(
        &fx.store,
        &get_project_record(&fx.store, &fx.project_id).unwrap(),
        "warp",
    )
    .unwrap();
    assert_ne!(
        rep.key, "warp",
        "the row must be filed under another agent for this test to mean anything"
    );
    assert!(rep.shared_by.contains(&"warp".to_string()));
    fx.store
        .set_setting("disabled_tools", &serde_json::json!([rep.key]).to_string())
        .unwrap();

    let plan =
        plan_project_deploy(&fx.store, &fx.project_id, &ids(&[&demo]), &["warp".into()]).unwrap();
    assert_eq!(plan[0].agent, rep.key);
    assert_eq!(
        PathBuf::from(&plan[0].path),
        fx.repo.join(".agents/skills/demo")
    );

    apply_project_deploy(&fx.store, &plan).unwrap();
    assert!(fx.repo.join(".agents/skills/demo/SKILL.md").is_file());
    fx.store
        .set_setting(
            "disabled_tools",
            &serde_json::to_string(&rep.shared_by).unwrap(),
        )
        .unwrap();
    assert!(
        plan_project_deploy(&fx.store, &fx.project_id, &ids(&[&demo]), &["warp".into()]).is_err()
    );
}

#[test]
fn a_missing_project_folder_is_refused_and_not_recreated() {
    let fx = fixture(&["claude_code"]);
    let demo = library_skill(&fx, "s-demo", "demo", "# Demo");
    fs::remove_dir_all(&fx.repo).unwrap();

    let err = plan_project_deploy(
        &fx.store,
        &fx.project_id,
        &ids(&[&demo]),
        &["claude_code".into()],
    )
    .unwrap_err();
    assert!(
        err.to_string().contains("Project path does not exist"),
        "{err}"
    );
    assert!(
        !fx.repo.exists(),
        "the project folder must not be recreated"
    );
    assert!(plan_project_undeploy(&fx.store, &fx.project_id, &ids(&[&demo]), &[]).is_err());
    assert!(plan_project_import(&fx.store, &fx.project_id, "demo", "claude_code").is_err());
}

/// A copied deployment the user edited holds content the library lacks.
#[test]
fn undeploy_refuses_a_copy_that_is_not_in_sync_unless_forced() {
    let fx = fixture(&["claude_code"]);
    fx.store.set_setting("sync_mode", "copy").unwrap();
    let demo = library_skill(&fx, "s-demo", "demo", "# Demo");
    let plan = plan_project_deploy(
        &fx.store,
        &fx.project_id,
        &ids(&[&demo]),
        &["claude_code".into()],
    )
    .unwrap();
    apply_project_deploy(&fx.store, &plan).unwrap();
    let copy = fx.repo.join(".claude/skills/demo");
    fs::write(
        copy.join("SKILL.md"),
        "---\nname: demo\n---\n# Edited in the project\n",
    )
    .unwrap();

    let removal = plan_project_undeploy(&fx.store, &fx.project_id, &ids(&[&demo]), &[]).unwrap();
    assert_eq!(removal.len(), 1);
    assert!(!removal[0].safe, "status {}", removal[0].sync_status);
    assert_eq!(
        conflict_paths(&project_removal_conflicts(&removal).unwrap()),
        vec![copy.clone()]
    );

    let err =
        remove_planned_project_copy(&fx.store, &fx.project_id, &removal[0], false).unwrap_err();
    assert_eq!(conflict_paths(&err).len(), 1);
    assert!(
        copy.join("SKILL.md").is_file(),
        "a refused removal deletes nothing"
    );

    remove_planned_project_copy(&fx.store, &fx.project_id, &removal[0], true).unwrap();
    assert!(!copy.exists());
}

#[test]
fn undeploy_removes_an_in_sync_copy_and_only_this_skills_copies() {
    let fx = fixture(&["claude_code"]);
    let demo = library_skill(&fx, "s-demo", "demo", "# Demo");
    let other = library_skill(&fx, "s-other", "other", "# Other");
    let plan = plan_project_deploy(
        &fx.store,
        &fx.project_id,
        &ids(&[&demo, &other]),
        &["claude_code".into()],
    )
    .unwrap();
    apply_project_deploy(&fx.store, &plan).unwrap();
    // A skill written in the project, matching nothing in the library.
    write_skill(&fx.repo.join(".claude/skills/mine"), "mine", "# Mine");

    let removal = plan_project_undeploy(&fx.store, &fx.project_id, &ids(&[&demo]), &[]).unwrap();
    assert_eq!(removal.len(), 1);
    assert_eq!(removal[0].relative_path, "demo");
    assert!(removal[0].safe);
    assert!(
        fx.repo.join(".claude/skills/demo").exists(),
        "planning must not delete"
    );

    fx.store
        .set_project_skill_agent_override(&fx.project_id, "demo", &["claude_code".into()])
        .unwrap();
    remove_planned_project_copy(&fx.store, &fx.project_id, &removal[0], false).unwrap();
    assert!(fx
        .store
        .get_project_skill_agent_overrides(&fx.project_id)
        .unwrap()
        .is_empty());
    assert!(!fx.repo.join(".claude/skills/demo").exists());
    assert!(fx.repo.join(".claude/skills/other").exists());
    assert!(fx.repo.join(".claude/skills/mine").exists());
}
/// Same layout, removing through the plan: the planned copy is the
/// disabled one, and only it goes.
#[test]
fn a_planned_removal_deletes_exactly_the_planned_copy() {
    let fx = fixture(&["claude_code"]);
    let demo = library_skill(&fx, "s-demo", "demo", "# Demo");
    let disabled = fx.repo.join(".claude/skills-disabled/demo");
    fs::create_dir_all(&disabled).unwrap();
    fs::copy(
        Path::new(&demo.central_path).join("SKILL.md"),
        disabled.join("SKILL.md"),
    )
    .unwrap();
    let junk = fx.repo.join(".claude/skills/demo");
    fs::create_dir_all(&junk).unwrap();
    fs::write(junk.join("notes.txt"), "mine").unwrap();

    let plan = plan_project_undeploy(&fx.store, &fx.project_id, &ids(&[&demo]), &[]).unwrap();
    assert_eq!(plan.len(), 1);
    assert_eq!(PathBuf::from(&plan[0].path), disabled);
    remove_planned_project_copy(&fx.store, &fx.project_id, &plan[0], false).unwrap();
    assert!(!disabled.exists());
    assert!(junk.join("notes.txt").is_file());
}

/// A link the user made to somewhere else is their configuration, even
/// when its target's content happens to equal the library's. Only a link
/// that resolves to the matched library skill's own directory is ours.
#[cfg(unix)]
#[test]
fn undeploy_refuses_a_symlink_that_does_not_point_at_the_library_copy() {
    let fx = fixture(&["claude_code"]);
    let demo = library_skill(&fx, "s-demo", "demo", "# Demo");
    let skills = fx.repo.join(".claude/skills");
    let link = skills.join("demo");

    for (label, body) in [
        ("different", "# Someone else's demo"),
        ("identical", "# Demo"),
    ] {
        let elsewhere = fx._tmp.path().join(format!("elsewhere-{label}/demo"));
        write_skill(&elsewhere, "demo", body);
        if label == "identical" {
            fs::copy(
                Path::new(&demo.central_path).join("SKILL.md"),
                elsewhere.join("SKILL.md"),
            )
            .unwrap();
        }
        let _ = fs::remove_file(&link);
        std::os::unix::fs::symlink(&elsewhere, &link).unwrap();

        let plan = plan_project_undeploy(&fx.store, &fx.project_id, &ids(&[&demo]), &[]).unwrap();
        assert_eq!(plan.len(), 1, "{label}");
        assert!(!plan[0].safe, "{label}: status {}", plan[0].sync_status);
        assert!(
            remove_planned_project_copy(&fx.store, &fx.project_id, &plan[0], false).is_err(),
            "{label}"
        );
        assert!(
            fs::symlink_metadata(&link).is_ok(),
            "{label}: the link stays"
        );
    }

    // Our own deployment (a link to the library copy) is still removable.
    fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(&demo.central_path, &link).unwrap();
    let plan = plan_project_undeploy(&fx.store, &fx.project_id, &ids(&[&demo]), &[]).unwrap();
    assert!(plan[0].safe);
    remove_planned_project_copy(&fx.store, &fx.project_id, &plan[0], false).unwrap();
    assert!(fs::symlink_metadata(&link).is_err());
    assert!(
        Path::new(&demo.central_path).join("SKILL.md").is_file(),
        "the library copy survives"
    );
}

/// Equal hashes do not prove a copy holds nothing of its own: the hash
/// skips `.gitignore`, `.git` and links (#593). Anything in the copy that
/// the library copy lacks makes the removal unsafe.
#[cfg(unix)]
#[test]
fn undeploy_refuses_an_in_sync_copy_holding_entries_the_library_lacks() {
    let fx = fixture(&["claude_code"]);
    fx.store.set_setting("sync_mode", "copy").unwrap();
    let demo = library_skill(&fx, "s-demo", "demo", "# Demo");
    let copy = fx.repo.join(".claude/skills/demo");
    type Extra = (&'static str, fn(&Path));
    let extras: [Extra; 3] = [
        (".gitignore", |copy| {
            fs::write(copy.join(".gitignore"), "secrets/\n").unwrap()
        }),
        (".git", |copy| {
            fs::create_dir_all(copy.join(".git")).unwrap();
            fs::write(copy.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        }),
        ("link", |copy| {
            std::os::unix::fs::symlink("/tmp", copy.join("link")).unwrap()
        }),
    ];

    for (label, add_extra) in extras {
        let _ = fs::remove_dir_all(&copy);
        let plan = plan_project_deploy(
            &fx.store,
            &fx.project_id,
            &ids(&[&demo]),
            &["claude_code".into()],
        )
        .unwrap();
        apply_project_deploy(&fx.store, &plan).unwrap();
        add_extra(&copy);

        let removal =
            plan_project_undeploy(&fx.store, &fx.project_id, &ids(&[&demo]), &[]).unwrap();
        assert_eq!(
            removal[0].sync_status, "in_sync",
            "{label}: the hash cannot see it"
        );
        assert!(!removal[0].safe, "{label}: must not be safe");
        assert!(
            remove_planned_project_copy(&fx.store, &fx.project_id, &removal[0], false).is_err(),
            "{label}"
        );
        assert!(copy.exists(), "{label}: kept");
    }

    // A plain copy with nothing extra is still removable.
    fs::remove_dir_all(&copy).unwrap();
    let plan = plan_project_deploy(
        &fx.store,
        &fx.project_id,
        &ids(&[&demo]),
        &["claude_code".into()],
    )
    .unwrap();
    apply_project_deploy(&fx.store, &plan).unwrap();
    assert!(plan_project_undeploy(&fx.store, &fx.project_id, &ids(&[&demo]), &[]).unwrap()[0].safe);
}
/// Review finding 4: whether an import may overwrite is decided under the
/// repo lock. Here another writer installs a differing "mine" while the
/// import waits for the lock; without --force it must be refused, not
/// overwritten on the strength of a plan made before the lock.
#[test]
fn import_decides_whether_it_overwrites_under_the_lock() {
    let fx = fixture(&["claude_code"]);
    write_skill(
        &fx.repo.join(".claude/skills/mine"),
        "mine",
        "# Project version",
    );
    let held = RepoLock::acquire_foreground("test holds the lock").unwrap();

    let result = std::thread::scope(|scope| {
        let import = scope.spawn(|| {
            import_project_skill_to_center_internal(
                &fx.store,
                fx.project_id.clone(),
                "mine".into(),
                "claude_code".into(),
                false,
            )
        });
        // Long enough for the import to plan and block on the lock.
        std::thread::sleep(std::time::Duration::from_millis(500));
        library_skill(&fx, "s-mine", "mine", "# Someone else's version");
        drop(held);
        import.join().unwrap()
    });

    let err = result.expect_err("an overwrite without --force must be refused");
    assert_eq!(conflict_paths(&err).len(), 1);
    let library = central_repo::skills_dir().join("mine/SKILL.md");
    assert!(fs::read_to_string(library)
        .unwrap()
        .contains("Someone else's version"));
}

/// Review finding 7: a dry run must fail where the run certainly will.
/// A library skill whose own directory is gone cannot be deployed.
#[test]
fn deploy_plan_refuses_a_library_skill_whose_directory_is_missing() {
    let fx = fixture(&["claude_code"]);
    let demo = library_skill(&fx, "s-demo", "demo", "# Demo");
    fs::remove_dir_all(&demo.central_path).unwrap();

    let err = plan_project_deploy(
        &fx.store,
        &fx.project_id,
        &ids(&[&demo]),
        &["claude_code".into()],
    )
    .expect_err("the run would fail, so the plan must");
    assert!(err.to_string().contains(&demo.central_path), "{err}");
    assert!(fs::symlink_metadata(fx.repo.join(".claude/skills/demo")).is_err());
}

/// A skill name the installer rejects (`...` is empty once trailing dots
/// go) fails the import plan as it fails the import.
#[test]
fn import_plan_refuses_a_name_the_installer_rejects() {
    let fx = fixture(&["claude_code"]);
    write_skill(&fx.repo.join(".claude/skills/dots"), "...", "# Dots");

    let real = import_project_skill_to_center_internal(
        &fx.store,
        fx.project_id.clone(),
        "dots".into(),
        "claude_code".into(),
        false,
    );
    assert!(real.is_err(), "the installer rejects the name");
    let err = plan_project_import(&fx.store, &fx.project_id, "dots", "claude_code")
        .expect_err("the plan must refuse what the run refuses");
    assert!(err.to_string().contains("Invalid skill name"), "{err}");
    assert!(fx.store.get_all_skills().unwrap().is_empty());
}

/// Updating a library skill from a project replaces its directory, so a
/// record that points outside the library is refused and that folder kept
/// (#422).
#[test]
fn import_over_a_record_outside_the_library_is_refused() {
    let fx = fixture(&["claude_code"]);
    let outside = central_repo::skills_dir().join("../outside");
    write_skill(&outside, "demo", "# Old");
    fs::write(outside.join("keep.txt"), "mine").unwrap();
    let hash = content_hash::hash_entries(&content_hash::list_content_files(&outside));
    fx.store
        .insert_skill(&SkillRecord {
            id: "s-demo".to_string(),
            name: "demo".to_string(),
            description: None,
            source_type: "local".to_string(),
            source_ref: None,
            source_ref_resolved: None,
            source_subpath: None,
            source_branch: None,
            source_revision: None,
            remote_revision: None,
            central_path: outside.to_string_lossy().to_string(),
            content_hash: Some(hash),
            enabled: true,
            created_at: 0,
            updated_at: 0,
            status: "ok".to_string(),
            update_status: "local_only".to_string(),
            last_checked_at: None,
            last_check_error: None,
        })
        .unwrap();
    write_skill(&fx.repo.join(".claude/skills/demo"), "demo", "# New");

    let result = import_project_skill_to_center_internal(
        &fx.store,
        fx.project_id.clone(),
        "demo".into(),
        "claude_code".into(),
        true,
    );
    assert!(result.is_err(), "got {result:?}");
    assert_eq!(
        fs::read_to_string(outside.join("keep.txt")).unwrap(),
        "mine"
    );
}

#[test]
fn import_creates_a_library_skill_with_metadata_and_audit() {
    let fx = fixture(&["claude_code"]);
    write_skill(&fx.repo.join(".claude/skills/mine"), "mine", "# Mine");
    assert!(!sync_metadata::has_complete_skill_snapshot());

    let plan = plan_project_import(&fx.store, &fx.project_id, "mine", "claude_code").unwrap();
    assert_eq!(plan.action, ProjectImportAction::Create);
    assert!(
        fx.store.get_all_skills().unwrap().is_empty(),
        "planning must not write the library"
    );

    let done = import_project_skill_to_center_internal(
        &fx.store,
        fx.project_id.clone(),
        "mine".into(),
        "claude_code".into(),
        false,
    )
    .unwrap();
    assert_eq!(done.action, ProjectImportAction::Create);
    let skills = fx.store.get_all_skills().unwrap();
    assert_eq!(skills.len(), 1);
    assert_eq!(Some(skills[0].id.clone()), done.skill_id);
    assert!(Path::new(&skills[0].central_path)
        .join("SKILL.md")
        .is_file());
    assert!(fx
        .store
        .list_audit(None)
        .unwrap()
        .iter()
        .any(|e| e.action == "import"));
    assert!(
        sync_metadata::has_complete_skill_snapshot(),
        "sync metadata must be written"
    );

    let again = plan_project_import(&fx.store, &fx.project_id, "mine", "claude_code").unwrap();
    assert_eq!(again.action, ProjectImportAction::Unchanged);
}

#[test]
fn import_needs_force_to_overwrite_a_differing_library_copy() {
    let fx = fixture(&["claude_code"]);
    fx.store.set_setting("sync_mode", "copy").unwrap();
    let demo = library_skill(&fx, "s-demo", "demo", "# Demo");
    let plan = plan_project_deploy(
        &fx.store,
        &fx.project_id,
        &ids(&[&demo]),
        &["claude_code".into()],
    )
    .unwrap();
    apply_project_deploy(&fx.store, &plan).unwrap();
    fs::write(
        fx.repo.join(".claude/skills/demo/SKILL.md"),
        "---\nname: demo\n---\n# Better\n",
    )
    .unwrap();
    let library_file = Path::new(&demo.central_path).join("SKILL.md");
    let before = fs::read_to_string(&library_file).unwrap();

    assert_eq!(
        plan_project_import(&fx.store, &fx.project_id, "demo", "claude_code")
            .unwrap()
            .action,
        ProjectImportAction::Overwrite
    );
    let err = import_project_skill_to_center_internal(
        &fx.store,
        fx.project_id.clone(),
        "demo".into(),
        "claude_code".into(),
        false,
    )
    .unwrap_err();
    assert_eq!(
        conflict_paths(&err),
        vec![PathBuf::from(&demo.central_path)]
    );
    assert_eq!(
        fs::read_to_string(&library_file).unwrap(),
        before,
        "refused import must not write"
    );

    let done = import_project_skill_to_center_internal(
        &fx.store,
        fx.project_id.clone(),
        "demo".into(),
        "claude_code".into(),
        true,
    )
    .unwrap();
    assert_eq!(done.action, ProjectImportAction::Overwrite);
    assert!(fs::read_to_string(&library_file)
        .unwrap()
        .contains("# Better"));
}

/// Two agents' copies both differ from the library: pushing either would
/// make the other look stale and invite overwriting it.
#[test]
fn import_refuses_when_several_copies_differ_even_with_force() {
    let fx = fixture(&["claude_code", "cursor"]);
    write_skill(
        &fx.repo.join(".claude/skills/mine"),
        "mine",
        "# Claude edit",
    );
    write_skill(
        &fx.repo.join(".agents/skills/mine"),
        "mine",
        "# Cursor edit",
    );

    for force in [false, true] {
        let err = import_project_skill_to_center_internal(
            &fx.store,
            fx.project_id.clone(),
            "mine".into(),
            "claude_code".into(),
            force,
        )
        .unwrap_err();
        assert_eq!(conflict_paths(&err).len(), 2, "force={force}");
    }
    assert!(plan_project_import(&fx.store, &fx.project_id, "mine", "cursor").is_err());
    assert!(fx.store.get_all_skills().unwrap().is_empty());
}

/// #653: a project directory Antigravity reads gets copies, whichever
/// agent's row deploys into it and in whatever order the adapters come;
/// not when Antigravity is unusable or the directory is someone else's.
#[test]
fn project_dir_read_by_antigravity_needs_a_usable_antigravity() {
    use crate::core::tool_adapters::default_tool_adapters;
    let adapters = default_tool_adapters();
    let sharer = adapters
        .iter()
        .find(|a| a.key != "antigravity" && a.project_relative_skills_dir() == ".agents/skills")
        .expect("another agent shares .agents/skills")
        .key
        .clone();
    let all = |_: &crate::core::tool_adapters::ToolAdapter| true;
    assert!(super::project_dir_read_by_antigravity(
        &sharer, &adapters, all
    ));
    assert!(super::project_dir_read_by_antigravity(
        "antigravity",
        &adapters,
        all
    ));
    let mut reversed = default_tool_adapters();
    reversed.reverse();
    assert!(super::project_dir_read_by_antigravity(
        &sharer, &reversed, all
    ));

    let not_antigravity = |a: &crate::core::tool_adapters::ToolAdapter| a.key != "antigravity";
    assert!(!super::project_dir_read_by_antigravity(
        &sharer,
        &adapters,
        not_antigravity
    ));
    assert!(!super::project_dir_read_by_antigravity(
        "claude_code",
        &adapters,
        all
    ));
}

#[test]
fn a_project_directory_antigravity_reads_gets_copies() {
    let fx = fixture(&["antigravity", "gitlab_duo"]);
    let demo = library_skill(&fx, "s-demo", "demo", "# Demo");
    let plan = plan_project_deploy(
        &fx.store,
        &fx.project_id,
        &ids(&[&demo]),
        &["gitlab_duo".into()],
    )
    .unwrap();
    apply_project_deploy(&fx.store, &plan).unwrap();
    let target = fx.repo.join(".agents/skills/demo");
    assert!(
        !fs::symlink_metadata(&target)
            .unwrap()
            .file_type()
            .is_symlink(),
        "a copy, not a link"
    );
    assert!(target.join("SKILL.md").is_file());
}
#[cfg(unix)]
#[test]
fn a_project_directory_without_a_usable_antigravity_keeps_links() {
    let fx = fixture(&["antigravity", "gitlab_duo"]);
    fx.store
        .set_setting("disabled_tools", r#"["antigravity"]"#)
        .unwrap();
    let demo = library_skill(&fx, "s-demo", "demo", "# Demo");
    let plan = plan_project_deploy(
        &fx.store,
        &fx.project_id,
        &ids(&[&demo]),
        &["gitlab_duo".into()],
    )
    .unwrap();
    apply_project_deploy(&fx.store, &plan).unwrap();
    let target = fx.repo.join(".agents/skills/demo");
    assert!(fs::symlink_metadata(&target)
        .unwrap()
        .file_type()
        .is_symlink());
}
