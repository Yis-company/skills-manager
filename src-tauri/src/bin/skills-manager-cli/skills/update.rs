//! `skills update` and its dry-run partner `skills check`.

use anyhow::bail;
use app_lib::core::{skill_store::SkillStore, skill_update, skill_update_check};

use crate::reports::{CheckReport, UpdateReport};
use crate::skills::list::resolve_skill;

/// The reports go to stdout either way; a failure among them makes the command
/// fail too (stderr envelope, exit 1), as the manage-skills contract promises.
/// The other skills' updates stay applied. A held-back update is not a failure.
pub(super) fn update_outcome(reports: &[UpdateReport]) -> anyhow::Result<()> {
    let failed = reports.iter().filter(|r| r.error.is_some()).count();
    if failed > 0 {
        bail!(
            "{failed} of {} skill update(s) failed; each report's `error` says why, \
             and the rest were applied",
            reports.len()
        );
    }
    Ok(())
}

pub(crate) fn run_update(
    store: &SkillStore,
    reference: Option<&str>,
    all: bool,
) -> anyhow::Result<Vec<UpdateReport>> {
    let targets = select_skill_ids(store, reference, all)?;
    let proxy_url = store.proxy_url();
    let mut reports = Vec::new();

    for skill in targets {
        // A created or detached skill is absent from the batch report.
        if all
            && skill.source_ref.is_none()
            && matches!(skill.source_type.as_str(), "local" | "import")
        {
            continue;
        }
        if all && skill.update_status == "source_gone" {
            reports.push(UpdateReport {
                update_status: skill.update_status.clone(),
                skill_id: skill.id.clone(),
                name: skill.name.clone(),
                source_type: skill.source_type.clone(),
                refreshed: false,
                error: None,
                skipped: true,
                held_back_removals: Vec::new(),
            });
            continue;
        }
        let report = match skill.source_type.as_str() {
            "git" | "skillssh" => {
                match skill_update::update_git_skill_internal(
                    store,
                    &skill.id,
                    proxy_url.as_deref(),
                    None,
                    None,
                ) {
                    Ok(r) => UpdateReport {
                        update_status: r.skill.update_status.clone(),
                        skill_id: skill.id.clone(),
                        name: skill.name.clone(),
                        source_type: skill.source_type.clone(),
                        refreshed: r.content_changed,
                        error: None,
                        skipped: false,
                        held_back_removals: r
                            .pending_removals
                            .iter()
                            .map(|p| format!("{}: {}", p.location, p.path))
                            .collect(),
                    },
                    Err(e) => UpdateReport {
                        update_status: "error".to_string(),
                        skill_id: skill.id.clone(),
                        name: skill.name.clone(),
                        source_type: skill.source_type.clone(),
                        refreshed: false,
                        error: Some(e.message.clone()),
                        skipped: false,
                        held_back_removals: Vec::new(),
                    },
                }
            }
            "local" | "import" => {
                match skill_update::reimport_local_skill_internal(store, &skill.id, None) {
                    Ok(r) => UpdateReport {
                        update_status: r.skill.update_status.clone(),
                        skill_id: skill.id.clone(),
                        name: skill.name.clone(),
                        source_type: skill.source_type.clone(),
                        refreshed: r.pending_removals.is_empty(),
                        error: None,
                        skipped: false,
                        held_back_removals: r
                            .pending_removals
                            .iter()
                            .map(|p| format!("{}: {}", p.location, p.path))
                            .collect(),
                    },
                    Err(e) => UpdateReport {
                        update_status: "error".to_string(),
                        skill_id: skill.id.clone(),
                        name: skill.name.clone(),
                        source_type: skill.source_type.clone(),
                        refreshed: false,
                        error: Some(e.message.clone()),
                        skipped: false,
                        held_back_removals: Vec::new(),
                    },
                }
            }
            other => UpdateReport {
                update_status: skill.update_status.clone(),
                skill_id: skill.id.clone(),
                name: skill.name.clone(),
                source_type: skill.source_type.clone(),
                refreshed: false,
                // Naming the skill asks for this one; `--all` asks for every
                // skill that can be refreshed, which this is not.
                error: (!all).then(|| format!("source type '{other}' cannot be refreshed")),
                skipped: all,
                held_back_removals: Vec::new(),
            },
        };
        reports.push(report);
    }

    Ok(reports)
}

pub(crate) fn run_check(
    store: &SkillStore,
    reference: Option<&str>,
    all: bool,
    force: bool,
) -> anyhow::Result<Vec<CheckReport>> {
    let targets = select_skill_ids(store, reference, all)?;
    let proxy_url = store.proxy_url();
    let mut reports = Vec::new();

    for skill in targets {
        // Local and import skills are compared with their source folder, as the
        // app does (#590). Website snapshots have nothing to compare against.
        if (skill.source_ref.is_none() && matches!(skill.source_type.as_str(), "local" | "import"))
            || !matches!(
                skill.source_type.as_str(),
                "git" | "skillssh" | "local" | "import"
            )
        {
            reports.push(CheckReport {
                skill_id: skill.id.clone(),
                name: skill.name.clone(),
                source_type: skill.source_type.clone(),
                update_status: skill.update_status.clone(),
                last_check_error: skill.last_check_error.clone(),
                skipped: true,
            });
            continue;
        }
        // A local check only reads the disk, so the cache that spares remote
        // round-trips must not answer for it.
        let force = force || matches!(skill.source_type.as_str(), "local" | "import");
        let report = match skill_update_check::check_skill_update_internal(
            store,
            &skill.id,
            force,
            proxy_url.as_deref(),
        ) {
            Ok(dto) => CheckReport {
                skill_id: dto.id,
                name: dto.name,
                source_type: dto.source_type,
                update_status: dto.update_status,
                last_check_error: dto.last_check_error,
                skipped: false,
            },
            Err(e) => CheckReport {
                skill_id: skill.id.clone(),
                name: skill.name.clone(),
                source_type: skill.source_type.clone(),
                update_status: "error".to_string(),
                last_check_error: Some(e.message.clone()),
                skipped: false,
            },
        };
        reports.push(report);
    }

    Ok(reports)
}

fn select_skill_ids(
    store: &SkillStore,
    reference: Option<&str>,
    all: bool,
) -> anyhow::Result<Vec<app_lib::core::skill_store::SkillRecord>> {
    if let Some(r) = reference {
        if all {
            bail!("pass either a ref or --all, not both");
        }
        Ok(vec![resolve_skill(store, r)?])
    } else if all {
        Ok(store.get_all_skills()?)
    } else {
        bail!("pass a skill ref or --all")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{skills::run_skills, Cli, Commands};
    use app_lib::core::{installer, skill_store::SkillRecord};
    use clap::Parser;
    use std::fs;
    use tempfile::tempdir;
    #[test]
    fn update_failures_fail_the_command_and_all_skips_what_cannot_refresh() {
        let tmp = tempdir().unwrap();
        let store = std::sync::Arc::new(SkillStore::new(&tmp.path().join("skills.db")).unwrap());
        store
            .insert_skill(&SkillRecord {
                id: "site".to_string(),
                name: "site".to_string(),
                description: None,
                source_type: "well-known".to_string(),
                source_ref: Some("https://example.com".to_string()),
                source_ref_resolved: None,
                source_subpath: None,
                source_branch: None,
                source_revision: None,
                remote_revision: None,
                central_path: tmp
                    .path()
                    .join("central/site")
                    .to_string_lossy()
                    .to_string(),
                content_hash: None,
                enabled: true,
                created_at: 1,
                updated_at: 1,
                status: "ok".to_string(),
                update_status: "unknown".to_string(),
                last_checked_at: None,
                last_check_error: None,
            })
            .unwrap();

        // Asked for by name: it cannot be refreshed, and the exit code says so.
        let named = run_update(&store, Some("site"), false).unwrap();
        assert!(named[0].error.is_some());
        assert!(!named[0].skipped);
        assert!(update_outcome(&named).is_err());

        // `--all` means every skill that can be refreshed: passed over, no failure.
        let all = run_update(&store, None, true).unwrap();
        assert!(all[0].error.is_none());
        assert!(all[0].skipped);
        assert!(update_outcome(&all).is_ok());

        // Through the command's own dispatch, so dropping the check there fails
        // this test too.
        let dispatch = |args: &[&str]| {
            let cli = Cli::try_parse_from(
                std::iter::once("skills-manager-cli").chain(args.iter().copied()),
            )
            .unwrap();
            let Commands::Skills(args) = cli.command else {
                unreachable!()
            };
            run_skills(args, &store, true)
        };
        assert!(dispatch(&["skills", "update", "site"]).is_err());
        assert!(dispatch(&["skills", "update", "--all"]).is_ok());

        // A held-back update is reported, not failed.
        let held_back = UpdateReport {
            update_status: "update_available".to_string(),
            skill_id: "x".to_string(),
            name: "x".to_string(),
            source_type: "git".to_string(),
            refreshed: false,
            error: None,
            skipped: false,
            held_back_removals: vec!["library: notes.md".to_string()],
        };
        assert!(update_outcome(&[held_back]).is_ok());
    }

    #[test]
    fn update_all_skips_terminal_sources_and_reports_the_state() {
        let tmp = tempdir().unwrap();
        let store = SkillStore::new(&tmp.path().join("skills.db")).unwrap();
        store
            .insert_skill(&SkillRecord {
                id: "gone".into(),
                name: "gone".into(),
                description: None,
                source_type: "git".into(),
                source_ref: Some("file:///missing".into()),
                source_ref_resolved: None,
                source_subpath: Some("skills/gone".into()),
                source_branch: None,
                source_revision: None,
                remote_revision: None,
                central_path: tmp.path().join("gone").display().to_string(),
                content_hash: None,
                enabled: true,
                created_at: 1,
                updated_at: 1,
                status: "ok".into(),
                update_status: "source_gone".into(),
                last_checked_at: Some(1),
                last_check_error: None,
            })
            .unwrap();
        let reports = run_update(&store, None, true).unwrap();
        assert_eq!(reports.len(), 1);
        let json = serde_json::to_value(&reports[0]).unwrap();
        assert_eq!(json["update_status"], "source_gone");
        assert_eq!(json["skipped"], true);
        assert_eq!(json["refreshed"], false);
        assert!(json["error"].is_null());
        assert!(update_outcome(&reports).is_ok());
        let check = run_check(&store, None, true, false).unwrap();
        assert_eq!(check[0].update_status, "source_gone");
    }

    /// `skills check` on a local skill used to answer `skipped: true` with
    /// whatever status was stored, which reads as "checked, up to date" (#590).
    #[test]
    fn check_compares_a_local_skill_with_its_source_folder() {
        let tmp = tempdir().unwrap();
        let store = SkillStore::new(&tmp.path().join("skills.db")).unwrap();
        let source = tmp.path().join("work/demo");
        let central = tmp.path().join("central/demo");
        for dir in [&source, &central] {
            fs::create_dir_all(dir).unwrap();
            fs::write(dir.join("SKILL.md"), "---\nname: demo\n---\n").unwrap();
        }
        let hash = installer::hash_local_source(&source).unwrap();
        let record = |id: &str, source_type: &str| SkillRecord {
            id: id.to_string(),
            name: id.to_string(),
            description: None,
            source_type: source_type.to_string(),
            source_ref: Some(source.to_string_lossy().to_string()),
            source_ref_resolved: None,
            source_subpath: None,
            source_branch: None,
            source_revision: None,
            remote_revision: None,
            central_path: central.with_file_name(id).to_string_lossy().to_string(),
            content_hash: Some(hash.clone()),
            enabled: true,
            created_at: 1,
            updated_at: 1,
            status: "ok".to_string(),
            update_status: "unknown".to_string(),
            last_checked_at: None,
            last_check_error: None,
        };
        // As an install leaves it: checked a moment ago, nothing compared yet.
        let mut installed = record("demo", "local");
        installed.update_status = "local_only".to_string();
        installed.last_checked_at = Some(chrono::Utc::now().timestamp_millis());
        store.insert_skill(&installed).unwrap();
        let check = || {
            run_check(&store, Some("demo"), false, false)
                .unwrap()
                .remove(0)
        };

        let report = check();
        assert!(!report.skipped);
        assert_eq!(report.update_status, "up_to_date");

        fs::write(source.join("SKILL.md"), "---\nname: demo\n---\nedited\n").unwrap();
        assert_eq!(check().update_status, "update_available");

        fs::remove_dir_all(&source).unwrap();
        assert_eq!(check().update_status, "source_missing");

        store.insert_skill(&record("imported", "import")).unwrap();
        let report = run_check(&store, Some("imported"), false, false)
            .unwrap()
            .remove(0);
        assert_eq!(report.update_status, "source_missing");

        store.insert_skill(&record("site", "well-known")).unwrap();
        let report = run_check(&store, Some("site"), false, true)
            .unwrap()
            .remove(0);
        assert!(report.skipped);
    }
}
