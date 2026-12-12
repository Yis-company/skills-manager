//! Read-only skill queries: listings, documents and source diffs.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Instant;
use tauri::State;
use walkdir::WalkDir;

use super::types::{
    SkillDocumentDto, SkillFileContentDto, SkillFileDto, SkillSourceDiffDto,
    SkillSourceDiffEntryDto, SourceSkillDocumentDto,
};

use crate::core::{
    error::AppError,
    file_manager, git_fetcher,
    host::HostCtx,
    managed_skill::{managed_skill_to_dto, ManagedSkillDto},
    skill_install::resolve_skill_dir,
    skill_source::git_source_from_skill,
    skill_store::{SkillRecord, SkillStore},
    timing::should_log_first_or_slow,
};

static GET_MANAGED_SKILLS_FIRST_CALL: AtomicBool = AtomicBool::new(true);

#[tauri::command]
pub async fn get_managed_skills(ctx: State<'_, HostCtx>) -> Result<Vec<ManagedSkillDto>, AppError> {
    let ctx = ctx.inner().clone();
    tauri::async_runtime::spawn_blocking(move || get_managed_skills_core(&ctx)).await?
}

pub fn get_managed_skills_core(ctx: &HostCtx) -> Result<Vec<ManagedSkillDto>, AppError> {
    let store = ctx.store.clone();
    let start = Instant::now();
    let skills = store.get_all_skills().map_err(AppError::db)?;
    let all_targets = store.get_all_targets().map_err(AppError::db)?;
    let tags_map = store.get_tags_map().map_err(AppError::db)?;
    let count = skills.len();
    let dtos: Vec<ManagedSkillDto> = skills
        .into_iter()
        .map(|skill| managed_skill_to_dto(&store, skill, &all_targets, &tags_map))
        .collect();
    let elapsed_ms = start.elapsed().as_millis();
    if should_log_first_or_slow(&GET_MANAGED_SKILLS_FIRST_CALL, elapsed_ms, 100) {
        log::info!("get_managed_skills: {count} skills in {elapsed_ms} ms");
    }
    Ok(dtos)
}

#[tauri::command]
pub async fn get_skills_for_preset(
    preset_id: String,
    ctx: State<'_, HostCtx>,
) -> Result<Vec<ManagedSkillDto>, AppError> {
    let ctx = ctx.inner().clone();
    tauri::async_runtime::spawn_blocking(move || get_skills_for_preset_core(&ctx, preset_id))
        .await?
}

pub fn get_skills_for_preset_core(
    ctx: &HostCtx,
    preset_id: String,
) -> Result<Vec<ManagedSkillDto>, AppError> {
    let store = ctx.store.clone();
    let skills = store
        .get_skills_for_scenario(&preset_id)
        .map_err(AppError::db)?;
    let all_targets = store.get_all_targets().map_err(AppError::db)?;
    let tags_map = store.get_tags_map().map_err(AppError::db)?;

    Ok(skills
        .into_iter()
        .map(|skill| managed_skill_to_dto(&store, skill, &all_targets, &tags_map))
        .collect())
}

#[tauri::command]
pub async fn get_skill_document(
    skill_id: String,
    ctx: State<'_, HostCtx>,
) -> Result<SkillDocumentDto, AppError> {
    let ctx = ctx.inner().clone();
    tauri::async_runtime::spawn_blocking(move || get_skill_document_core(&ctx, skill_id)).await?
}

pub fn get_skill_document_core(
    ctx: &HostCtx,
    skill_id: String,
) -> Result<SkillDocumentDto, AppError> {
    let store = ctx.store.clone();
    let skill = store
        .get_skill_by_id(&skill_id)
        .map_err(AppError::db)?
        .ok_or_else(|| AppError::not_found("Skill not found"))?;

    let (filename, content) = read_skill_document_from_dir(Path::new(&skill.central_path))?;

    Ok(SkillDocumentDto {
        skill_id,
        filename,
        content,
        central_path: skill.central_path,
    })
}

#[tauri::command]
pub async fn get_source_skill_document(
    skill_id: String,
    ctx: State<'_, HostCtx>,
) -> Result<SourceSkillDocumentDto, AppError> {
    let ctx = ctx.inner().clone();
    tauri::async_runtime::spawn_blocking(move || get_source_skill_document_core(&ctx, skill_id))
        .await?
}

pub fn get_source_skill_document_core(
    ctx: &HostCtx,
    skill_id: String,
) -> Result<SourceSkillDocumentDto, AppError> {
    let store = ctx.store.clone();
    let proxy_url = store.proxy_url();
    let skill = store
        .get_skill_by_id(&skill_id)
        .map_err(AppError::db)?
        .ok_or_else(|| AppError::not_found("Skill not found"))?;

    if matches!(skill.source_type.as_str(), "local" | "import") {
        let source_path = skill.source_ref.as_ref().ok_or_else(|| {
            AppError::not_found("Local skill is missing its original source path")
        })?;
        let source_dir = PathBuf::from(source_path);
        if !source_dir.exists() {
            return Err(AppError::not_found("Original source path no longer exists"));
        }
        let (filename, content) = read_skill_document_from_dir(&source_dir)?;
        return Ok(SourceSkillDocumentDto {
            skill_id,
            filename,
            content,
            source_label: source_label_for_skill(&skill),
            revision: "workspace".to_string(),
        });
    }

    if !matches!(skill.source_type.as_str(), "git" | "skillssh") {
        return Err(AppError::invalid_input(
            "Skill does not support source diff preview",
        ));
    }

    let git_source = git_source_from_skill(&skill)?;
    git_fetcher::validate_git_url(&git_source.clone_url).map_err(AppError::git)?;
    let remote_revision = git_fetcher::resolve_remote_revision(
        &git_source.clone_url,
        git_source.branch.as_deref(),
        proxy_url.as_deref(),
    )
    .map_err(AppError::git)?;

    let temp_dir = git_fetcher::clone_repo_ref_scoped(
        &git_source.clone_url,
        git_source.branch.as_deref(),
        git_source.subpath.as_deref(),
        None,
        proxy_url.as_deref(),
        None,
    )
    .map_err(AppError::classify_git_error)?;

    let result = (|| -> Result<SourceSkillDocumentDto, AppError> {
        git_fetcher::checkout_revision(&temp_dir, &remote_revision).map_err(AppError::git)?;
        let skill_dir = resolve_skill_dir(
            &temp_dir,
            git_source.subpath.as_deref(),
            git_source.locator_skill_id.as_deref(),
        )?;
        let (filename, content) = read_skill_document_from_dir(&skill_dir)?;

        Ok(SourceSkillDocumentDto {
            skill_id,
            filename,
            content,
            source_label: source_label_for_skill(&skill),
            revision: remote_revision,
        })
    })();

    git_fetcher::cleanup_temp(&temp_dir);
    result
}

fn skill_central_dir(store: &SkillStore, skill_id: &str) -> Result<PathBuf, AppError> {
    let skill = store
        .get_skill_by_id(skill_id)
        .map_err(AppError::db)?
        .ok_or_else(|| AppError::not_found("Skill not found"))?;
    Ok(PathBuf::from(skill.central_path))
}

fn list_skill_files_in(dir: &Path) -> Vec<SkillFileDto> {
    crate::core::content_hash::list_content_files(dir)
        .into_iter()
        .map(|entry| SkillFileDto {
            size: std::fs::metadata(&entry.path).map(|m| m.len()).unwrap_or(0),
            executable: entry.is_executable(),
            relative_path: entry.relative_path,
        })
        .collect()
}

/// Reads only a file the content enumeration returned, looked up by exact
/// `relative_path`. The requested string is never joined onto the directory,
/// so `../`, absolute paths and symlinks out of the skill (the walk does not
/// follow them) cannot be reached.
fn read_skill_file_in(dir: &Path, relative_path: &str) -> Result<SkillFileContentDto, AppError> {
    let entry = crate::core::content_hash::list_content_files(dir)
        .into_iter()
        .find(|entry| entry.relative_path == relative_path)
        .ok_or_else(|| AppError::not_found(format!("File not found in skill: {relative_path}")))?;
    // Judge the size before reading, so a large model or archive in the skill
    // is not pulled into memory just to be reported as too large.
    let too_large = std::fs::metadata(&entry.path)
        .map(|m| m.len() > MAX_DIFF_FILE_BYTES as u64)
        .unwrap_or(false);
    let (kind, text) = if too_large {
        ("too_large", None)
    } else {
        // A read failure (permissions, a file removed since the walk) is an
        // error, not "binary": classify_diff_bytes treats None as binary for
        // the diff, where it means a side without the file.
        let bytes = std::fs::read(&entry.path)
            .map_err(|e| AppError::io(format!("Failed to read {relative_path}: {e}")))?;
        classify_diff_bytes(Some(bytes))
    };
    Ok(SkillFileContentDto {
        relative_path: entry.relative_path,
        content_kind: kind.into(),
        text,
    })
}

#[tauri::command]
pub async fn list_skill_files(
    skill_id: String,
    ctx: State<'_, HostCtx>,
) -> Result<Vec<SkillFileDto>, AppError> {
    let store = ctx.store.clone();
    tauri::async_runtime::spawn_blocking(move || list_skill_files_internal(&store, skill_id))
        .await?
}
pub fn list_skill_files_internal(
    store: &SkillStore,
    skill_id: String,
) -> Result<Vec<SkillFileDto>, AppError> {
    let dir = skill_central_dir(store, &skill_id)?;
    Ok(list_skill_files_in(&dir))
}

#[tauri::command]
pub async fn read_skill_file(
    skill_id: String,
    relative_path: String,
    ctx: State<'_, HostCtx>,
) -> Result<SkillFileContentDto, AppError> {
    let store = ctx.store.clone();
    tauri::async_runtime::spawn_blocking(move || {
        read_skill_file_internal(&store, skill_id, relative_path)
    })
    .await?
}
pub fn read_skill_file_internal(
    store: &SkillStore,
    skill_id: String,
    relative_path: String,
) -> Result<SkillFileContentDto, AppError> {
    let dir = skill_central_dir(store, &skill_id)?;
    read_skill_file_in(&dir, &relative_path)
}

/// Shows the skill's central copy in the file manager. The path comes from
/// the id, never from the frontend (same reasoning as `reveal_project_folder`).
#[tauri::command]
pub async fn reveal_skill_folder(
    skill_id: String,
    ctx: State<'_, HostCtx>,
) -> Result<(), AppError> {
    let store = ctx.store.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let path = skill_central_dir(&store, &skill_id)?;
        if !path.is_dir() {
            return Err(AppError::invalid_input(format!(
                "Folder does not exist: {}",
                path.display()
            )));
        }
        // explorer.exe exits non-zero even when it succeeds, so the platform
        // branch is judged by `exit_is_failure` rather than checked here.
        let status = file_manager::reveal_item(&path).map_err(AppError::io)?;
        if file_manager::exit_is_failure(status.success()) {
            return Err(AppError::io(format!(
                "File manager exited with status: {status}"
            )));
        }
        Ok(())
    })
    .await?
}

/// Files larger than this are flagged but not sent to the frontend — the
/// line diff is O(n²), so previewing a huge file would hang the UI.
const MAX_DIFF_FILE_BYTES: usize = 256 * 1024;

/// Classify a file's bytes for diffing: oversized and binary files get a
/// summary row instead of a text body.
fn classify_diff_bytes(bytes: Option<Vec<u8>>) -> (&'static str, Option<String>) {
    match bytes {
        Some(b) if b.len() > MAX_DIFF_FILE_BYTES => ("too_large", None),
        Some(b) if b.contains(&0) => ("binary", None),
        Some(b) => match String::from_utf8(b) {
            Ok(text) => ("text", Some(text)),
            Err(_) => ("binary", None),
        },
        None => ("binary", None),
    }
}

/// The source diff is a preview, so it is bounded however many files differ
/// (#658: 5,000+ changed files took the window to 13 GB). At most this many
/// entries are listed; the scan stops at the next difference.
const MAX_DIFF_ENTRIES: usize = 200;

/// Text sent across all entries, both sides together. Entries past it are
/// listed without their text (`"omitted"`).
const MAX_DIFF_TEXT_BYTES: usize = 2 * 1024 * 1024;

/// One side of a file pair: read only when small enough to preview, so a
/// large model or archive in the skill is never pulled into memory.
enum DiffSide {
    Bytes(Vec<u8>),
    TooLarge(u64),
    Unreadable,
}

fn read_diff_side(path: &Path) -> DiffSide {
    use std::io::Read;
    let len = match std::fs::metadata(path) {
        Ok(m) if m.len() > MAX_DIFF_FILE_BYTES as u64 => return DiffSide::TooLarge(m.len()),
        Ok(m) => m.len(),
        Err(_) => return DiffSide::Unreadable,
    };
    // Read no more than the limit even if the file grew since the stat.
    let mut bytes = Vec::with_capacity(len as usize);
    let read = std::fs::File::open(path).and_then(|f| {
        f.take(MAX_DIFF_FILE_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
    });
    match read {
        Ok(_) if bytes.len() > MAX_DIFF_FILE_BYTES => DiffSide::TooLarge(bytes.len() as u64),
        Ok(_) => DiffSide::Bytes(bytes),
        Err(_) => DiffSide::Unreadable,
    }
}

fn classify_diff_side(side: DiffSide) -> (&'static str, Option<String>) {
    match side {
        DiffSide::Bytes(bytes) => classify_diff_bytes(Some(bytes)),
        DiffSide::TooLarge(_) => ("too_large", None),
        DiffSide::Unreadable => ("binary", None),
    }
}

/// Compare two files too large to preview a block at a time.
fn same_large_file(a: &Path, b: &Path) -> bool {
    use std::io::Read;
    fn fill(file: &mut std::fs::File, buf: &mut [u8]) -> Option<usize> {
        let mut filled = 0;
        while filled < buf.len() {
            match file.read(&mut buf[filled..]) {
                Ok(0) => break,
                Ok(n) => filled += n,
                Err(_) => return None,
            }
        }
        Some(filled)
    }
    let (Ok(mut fa), Ok(mut fb)) = (std::fs::File::open(a), std::fs::File::open(b)) else {
        return false;
    };
    let mut ba = vec![0u8; 64 * 1024];
    let mut bb = vec![0u8; 64 * 1024];
    loop {
        match (fill(&mut fa, &mut ba), fill(&mut fb, &mut bb)) {
            (Some(na), Some(nb)) if na == nb && ba[..na] == bb[..nb] => {
                if na == 0 {
                    return true;
                }
            }
            _ => return false,
        }
    }
}

struct SourceDiffEntries {
    entries: Vec<SkillSourceDiffEntryDto>,
    truncated: bool,
}

/// Diff the whole content scope of two skill directories. `original_dir` is
/// the central copy (old), `updated_dir` is the source (new). Uses the same
/// file enumeration as the hash so it reports exactly what flips the badge,
/// within the preview's limits ([`MAX_DIFF_ENTRIES`], [`MAX_DIFF_TEXT_BYTES`]).
fn build_source_diff_entries(original_dir: &Path, updated_dir: &Path) -> SourceDiffEntries {
    use crate::core::content_hash::{self, ContentEntry};
    use std::collections::BTreeMap;

    let index = |dir: &Path| -> BTreeMap<String, ContentEntry> {
        content_hash::list_content_files(dir)
            .into_iter()
            .map(|e| (e.relative_path.clone(), e))
            .collect()
    };
    let original = index(original_dir);
    let updated = index(updated_dir);

    let mut keys: Vec<&String> = original.keys().chain(updated.keys()).collect();
    keys.sort();
    keys.dedup();

    let mut entries = Vec::new();
    let mut text_bytes = 0usize;
    let mut truncated = false;
    for key in keys {
        let entry = match (original.get(key), updated.get(key)) {
            (None, Some(u)) => {
                let (kind, text) = classify_diff_side(read_diff_side(&u.path));
                SkillSourceDiffEntryDto {
                    relative_path: key.clone(),
                    status: "added".into(),
                    content_kind: kind.into(),
                    original_text: None,
                    updated_text: text,
                    executable_before: false,
                    executable_after: u.is_executable(),
                }
            }
            (Some(o), None) => {
                let (kind, text) = classify_diff_side(read_diff_side(&o.path));
                SkillSourceDiffEntryDto {
                    relative_path: key.clone(),
                    status: "removed".into(),
                    content_kind: kind.into(),
                    original_text: text,
                    updated_text: None,
                    executable_before: o.is_executable(),
                    executable_after: false,
                }
            }
            (Some(o), Some(u)) => {
                let o_side = read_diff_side(&o.path);
                let u_side = read_diff_side(&u.path);
                let exec_before = o.is_executable();
                let exec_after = u.is_executable();
                let bytes_equal = match (&o_side, &u_side) {
                    (DiffSide::Bytes(a), DiffSide::Bytes(b)) => a == b,
                    (DiffSide::TooLarge(a), DiffSide::TooLarge(b)) => {
                        a == b && same_large_file(&o.path, &u.path)
                    }
                    _ => false,
                };

                if bytes_equal {
                    if exec_before == exec_after {
                        continue; // unchanged — must match the hash's verdict
                    }
                    SkillSourceDiffEntryDto {
                        relative_path: key.clone(),
                        status: "modified".into(),
                        content_kind: "permission_only".into(),
                        original_text: None,
                        updated_text: None,
                        executable_before: exec_before,
                        executable_after: exec_after,
                    }
                } else {
                    let (o_kind, o_text) = classify_diff_side(o_side);
                    let (u_kind, u_text) = classify_diff_side(u_side);
                    let (kind, original_text, updated_text) =
                        if o_kind == "text" && u_kind == "text" {
                            ("text", o_text, u_text)
                        } else if o_kind == "too_large" || u_kind == "too_large" {
                            ("too_large", None, None)
                        } else {
                            ("binary", None, None)
                        };
                    SkillSourceDiffEntryDto {
                        relative_path: key.clone(),
                        status: "modified".into(),
                        content_kind: kind.into(),
                        original_text,
                        updated_text,
                        executable_before: exec_before,
                        executable_after: exec_after,
                    }
                }
            }
            (None, None) => continue,
        };

        if entries.len() == MAX_DIFF_ENTRIES {
            truncated = true;
            break;
        }
        let mut entry = entry;
        if entry.content_kind == "text" {
            let size = entry.original_text.as_ref().map_or(0, String::len)
                + entry.updated_text.as_ref().map_or(0, String::len);
            if text_bytes + size > MAX_DIFF_TEXT_BYTES {
                entry.content_kind = "omitted".into();
                entry.original_text = None;
                entry.updated_text = None;
            } else {
                text_bytes += size;
            }
        }
        entries.push(entry);
    }

    SourceDiffEntries { entries, truncated }
}

#[tauri::command]
pub async fn get_skill_source_diff(
    skill_id: String,
    ctx: State<'_, HostCtx>,
) -> Result<SkillSourceDiffDto, AppError> {
    let ctx = ctx.inner().clone();
    tauri::async_runtime::spawn_blocking(move || get_skill_source_diff_core(&ctx, skill_id)).await?
}

pub fn get_skill_source_diff_core(
    ctx: &HostCtx,
    skill_id: String,
) -> Result<SkillSourceDiffDto, AppError> {
    let store = ctx.store.clone();
    let proxy_url = store.proxy_url();
    let skill = store
        .get_skill_by_id(&skill_id)
        .map_err(AppError::db)?
        .ok_or_else(|| AppError::not_found("Skill not found"))?;

    let central_dir = PathBuf::from(&skill.central_path);
    let source_label = source_label_for_skill(&skill);

    if matches!(skill.source_type.as_str(), "local" | "import") {
        let source_path = skill.source_ref.as_ref().ok_or_else(|| {
            AppError::not_found("Local skill is missing its original source path")
        })?;
        let source_dir = PathBuf::from(source_path);
        if !source_dir.exists() {
            return Err(AppError::not_found("Original source path no longer exists"));
        }
        let entries = build_source_diff_entries(&central_dir, &source_dir);
        return Ok(SkillSourceDiffDto {
            skill_id,
            source_label,
            revision: "workspace".to_string(),
            entries: entries.entries,
            truncated: entries.truncated,
        });
    }

    if !matches!(skill.source_type.as_str(), "git" | "skillssh") {
        return Err(AppError::invalid_input(
            "Skill does not support source diff preview",
        ));
    }

    let git_source = git_source_from_skill(&skill)?;
    git_fetcher::validate_git_url(&git_source.clone_url).map_err(AppError::git)?;
    let remote_revision = git_fetcher::resolve_remote_revision(
        &git_source.clone_url,
        git_source.branch.as_deref(),
        proxy_url.as_deref(),
    )
    .map_err(AppError::git)?;

    let temp_dir = git_fetcher::clone_repo_ref_scoped(
        &git_source.clone_url,
        git_source.branch.as_deref(),
        git_source.subpath.as_deref(),
        None,
        proxy_url.as_deref(),
        None,
    )
    .map_err(AppError::classify_git_error)?;

    let result = (|| -> Result<SkillSourceDiffDto, AppError> {
        git_fetcher::checkout_revision(&temp_dir, &remote_revision).map_err(AppError::git)?;
        let skill_dir = resolve_skill_dir(
            &temp_dir,
            git_source.subpath.as_deref(),
            git_source.locator_skill_id.as_deref(),
        )?;
        let entries = build_source_diff_entries(&central_dir, &skill_dir);
        Ok(SkillSourceDiffDto {
            skill_id,
            source_label,
            revision: remote_revision,
            entries: entries.entries,
            truncated: entries.truncated,
        })
    })();

    git_fetcher::cleanup_temp(&temp_dir);
    result
}

fn read_skill_document_from_dir(dir: &Path) -> Result<(String, String), AppError> {
    let candidates = [
        "SKILL.md",
        "skill.md",
        "CLAUDE.md",
        "claude.md",
        "README.md",
        "readme.md",
    ];

    for name in &candidates {
        let path = dir.join(name);
        if path.exists() {
            let content = std::fs::read_to_string(&path)?;
            return Ok((name.to_string(), content));
        }
    }

    for e in WalkDir::new(dir).max_depth(4).into_iter().flatten() {
        let fname = e.file_name().to_string_lossy();
        if candidates.contains(&fname.as_ref()) {
            let content = std::fs::read_to_string(e.path())?;
            return Ok((fname.to_string(), content));
        }
    }

    Err(AppError::not_found("No documentation file found"))
}

fn source_label_for_skill(skill: &SkillRecord) -> String {
    match skill.source_type.as_str() {
        "skillssh" => "skills.sh".to_string(),
        "git" => "Git".to_string(),
        "local" => "Local".to_string(),
        "import" => "Imported".to_string(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::{tempdir, TempDir};
    fn diff_dirs() -> (TempDir, PathBuf, PathBuf) {
        let tmp = tempdir().unwrap();
        let (old, new) = (tmp.path().join("old"), tmp.path().join("new"));
        fs::create_dir_all(&old).unwrap();
        fs::create_dir_all(&new).unwrap();
        fs::write(old.join("SKILL.md"), "# Demo\n").unwrap();
        fs::write(new.join("SKILL.md"), "# Demo\n").unwrap();
        (tmp, old, new)
    }

    /// #658: thousands of changed files list only the first
    /// MAX_DIFF_ENTRIES and say there are more.
    #[test]
    fn source_diff_lists_at_most_max_entries_and_flags_the_rest() {
        let (_tmp, old, new) = diff_dirs();
        for i in 0..MAX_DIFF_ENTRIES + 50 {
            fs::write(new.join(format!("f{i:04}.txt")), "x\n").unwrap();
        }
        let diff = build_source_diff_entries(&old, &new);
        assert_eq!(diff.entries.len(), MAX_DIFF_ENTRIES);
        assert!(diff.truncated);
        assert_eq!(diff.entries[0].relative_path, "f0000.txt");

        let (_tmp, old, new) = diff_dirs();
        for i in 0..3 {
            fs::write(new.join(format!("f{i}.txt")), "x\n").unwrap();
        }
        let diff = build_source_diff_entries(&old, &new);
        assert_eq!(diff.entries.len(), 3);
        assert!(!diff.truncated);
    }

    /// Text across entries stays within MAX_DIFF_TEXT_BYTES; the files past it
    /// are still listed, without their text.
    #[test]
    fn source_diff_text_stays_within_the_budget() {
        let (_tmp, old, new) = diff_dirs();
        let body = "line\n".repeat(MAX_DIFF_FILE_BYTES / 5 - 1);
        let files = MAX_DIFF_TEXT_BYTES / body.len() + 5;
        for i in 0..files {
            fs::write(new.join(format!("f{i:02}.md")), &body).unwrap();
        }
        let diff = build_source_diff_entries(&old, &new);
        assert_eq!(diff.entries.len(), files);
        let sent: usize = diff
            .entries
            .iter()
            .map(|e| e.updated_text.as_ref().map_or(0, String::len))
            .sum();
        assert!(sent <= MAX_DIFF_TEXT_BYTES, "sent {sent} bytes");
        assert_eq!(diff.entries[0].content_kind, "text");
        let omitted = diff
            .entries
            .iter()
            .filter(|e| e.content_kind == "omitted")
            .count();
        assert!(omitted >= 5, "only {omitted} omitted");
        assert!(diff
            .entries
            .iter()
            .filter(|e| e.content_kind == "omitted")
            .all(|e| e.updated_text.is_none()));
    }

    /// Files too large to preview are compared by content without being read
    /// whole: an identical pair is unchanged, a same-sized different pair is
    /// reported as too large.
    #[test]
    fn source_diff_compares_large_files_by_content() {
        let (_tmp, old, new) = diff_dirs();
        let big = "a".repeat(MAX_DIFF_FILE_BYTES + 100_000);
        fs::write(old.join("same.bin"), &big).unwrap();
        fs::write(new.join("same.bin"), &big).unwrap();
        let mut changed = big.clone();
        changed.replace_range(
            MAX_DIFF_FILE_BYTES + 50_000..MAX_DIFF_FILE_BYTES + 50_001,
            "b",
        );
        fs::write(old.join("changed.bin"), &big).unwrap();
        fs::write(new.join("changed.bin"), &changed).unwrap();

        let diff = build_source_diff_entries(&old, &new);
        let paths: Vec<_> = diff
            .entries
            .iter()
            .map(|e| (e.relative_path.as_str(), e.content_kind.as_str()))
            .collect();
        assert_eq!(paths, [("changed.bin", "too_large")]);
    }

    fn skill_files_fixture() -> (TempDir, PathBuf) {
        let tmp = tempdir().unwrap();
        let skill = tmp.path().join("skill");
        fs::create_dir_all(skill.join("references")).unwrap();
        fs::write(skill.join("SKILL.md"), "# Demo\n").unwrap();
        fs::write(skill.join("references/notes.md"), "notes").unwrap();
        fs::write(skill.join("logo.bin"), [0u8, 1, 2, 3]).unwrap();
        fs::write(skill.join("big.txt"), "a".repeat(MAX_DIFF_FILE_BYTES + 1)).unwrap();
        // A sibling outside the skill that a traversal would reach.
        fs::write(tmp.path().join("secret.txt"), "outside").unwrap();
        (tmp, skill)
    }

    #[test]
    fn list_skill_files_returns_content_scope_with_sizes() {
        let (_tmp, skill) = skill_files_fixture();
        fs::create_dir_all(skill.join(".git")).unwrap();
        fs::write(skill.join(".git/HEAD"), "ref").unwrap();

        let files = list_skill_files_in(&skill);
        let paths: Vec<&str> = files.iter().map(|f| f.relative_path.as_str()).collect();
        assert_eq!(
            paths,
            ["SKILL.md", "big.txt", "logo.bin", "references/notes.md"]
        );
        let notes = files
            .iter()
            .find(|f| f.relative_path == "references/notes.md")
            .unwrap();
        assert_eq!(notes.size, 5);
        assert!(!notes.executable);
    }

    #[cfg(unix)]
    #[test]
    fn list_skill_files_marks_executables() {
        use std::os::unix::fs::PermissionsExt;
        let (_tmp, skill) = skill_files_fixture();
        let script = skill.join("run.sh");
        fs::write(&script, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();

        let files = list_skill_files_in(&skill);
        assert!(
            files
                .iter()
                .find(|f| f.relative_path == "run.sh")
                .unwrap()
                .executable
        );
        assert!(
            !files
                .iter()
                .find(|f| f.relative_path == "SKILL.md")
                .unwrap()
                .executable
        );
    }

    #[test]
    fn read_skill_file_classifies_text_binary_and_too_large() {
        let (_tmp, skill) = skill_files_fixture();

        let text = read_skill_file_in(&skill, "references/notes.md").unwrap();
        assert_eq!(text.content_kind, "text");
        assert_eq!(text.text.as_deref(), Some("notes"));

        let binary = read_skill_file_in(&skill, "logo.bin").unwrap();
        assert_eq!(binary.content_kind, "binary");
        assert!(binary.text.is_none());

        let big = read_skill_file_in(&skill, "big.txt").unwrap();
        assert_eq!(big.content_kind, "too_large");
        assert!(big.text.is_none());
    }

    /// An unreadable file pins both rules: a large one is judged from its size
    /// without being read (reading it would fail), and a small one reports the
    /// read failure instead of passing for binary.
    #[cfg(unix)]
    #[test]
    fn read_skill_file_judges_size_unread_and_reports_read_failures() {
        use std::os::unix::fs::PermissionsExt;
        let (_tmp, skill) = skill_files_fixture();
        let small = skill.join("locked.md");
        fs::write(&small, "locked").unwrap();
        for name in ["big.txt", "locked.md"] {
            fs::set_permissions(skill.join(name), fs::Permissions::from_mode(0o000)).unwrap();
        }
        // Root reads through 0o000, so there is nothing to pin.
        if fs::read(&small).is_ok() {
            return;
        }

        let big = read_skill_file_in(&skill, "big.txt").unwrap();
        assert_eq!(big.content_kind, "too_large");
        assert!(read_skill_file_in(&skill, "locked.md").is_err());
    }

    #[test]
    fn read_skill_file_only_reads_listed_paths() {
        let (tmp, skill) = skill_files_fixture();
        let outside = tmp.path().join("secret.txt");
        let absolute = outside.to_string_lossy().into_owned();
        for path in [
            "../secret.txt",
            "references/../../secret.txt",
            absolute.as_str(),
            "./SKILL.md",
            "references",
            "missing.md",
        ] {
            assert!(
                read_skill_file_in(&skill, path).is_err(),
                "{path} must not be readable"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn read_skill_file_does_not_follow_symlinks_out_of_the_skill() {
        let (tmp, skill) = skill_files_fixture();
        std::os::unix::fs::symlink(tmp.path().join("secret.txt"), skill.join("link.txt")).unwrap();

        assert!(list_skill_files_in(&skill)
            .iter()
            .all(|f| f.relative_path != "link.txt"));
        assert!(read_skill_file_in(&skill, "link.txt").is_err());
    }
}
