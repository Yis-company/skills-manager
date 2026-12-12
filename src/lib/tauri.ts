import { invoke, invokeLocal } from "./hostCall";

// ── Types ──

export type ToolCategory = "coding" | "lobster";

export interface ToolInfo {
  key: string;
  display_name: string;
  installed: boolean;
  skills_dir: string;
  enabled: boolean;
  is_custom: boolean;
  has_path_override: boolean;
  project_relative_skills_dir: null | string;
  has_project_path_override: boolean;
  category: ToolCategory;
  icon?: null | string;
}

export interface ManagedSkill {
  id: string;
  name: string;
  description: null | string;
  /** SKILL.md frontmatter author, when the skill names one. */
  author: null | string;
  source_type: string;
  source_ref: null | string;
  source_ref_resolved: null | string;
  source_subpath: null | string;
  source_branch: null | string;
  source_revision: null | string;
  remote_revision: null | string;
  update_status: string;
  last_checked_at: null | number;
  last_check_error: null | string;
  central_path: string;
  enabled: boolean;
  created_at: number;
  updated_at: number;
  status: string;
  targets: SkillTarget[];
  preset_ids: string[];
  tags: string[];
}

export interface SkillTarget {
  id: string;
  skill_id: string;
  tool: string;
  target_path: string;
  mode: string;
  status: string;
  synced_at: null | number;
}

export interface SkillToolToggle {
  tool: string;
  display_name: string;
  installed: boolean;
  globally_enabled: boolean;
  enabled: boolean;
  deployed?: boolean;
}

export interface SkillDocument {
  skill_id: string;
  filename: string;
  content: string;
  central_path: string;
}

export interface SourceSkillDocument {
  skill_id: string;
  filename: string;
  content: string;
  source_label: string;
  revision: string;
}

/** A file in a skill's central copy (same scope as the content hash and the diff). */
export interface SkillFile {
  relative_path: string;
  size: number;
  executable: boolean;
}

export interface SkillFileContent {
  relative_path: string;
  content_kind: "binary" | "text" | "too_large";
  /** Present only when `content_kind === "text"`. */
  text: null | string;
}

export type SkillSourceDiffStatus = "added" | "modified" | "removed";

export type SkillSourceDiffContentKind =
  | "binary"
  | "omitted"
  | "permission_only"
  | "text"
  /** Text past the preview's total budget, listed without its content. */
  | "too_large";

export interface SkillSourceDiffEntry {
  relative_path: string;
  status: SkillSourceDiffStatus;
  content_kind: SkillSourceDiffContentKind;
  original_text: null | string;
  updated_text: null | string;
  executable_before: boolean;
  executable_after: boolean;
}

export interface SkillSourceDiff {
  skill_id: string;
  source_label: string;
  revision: string;
  entries: SkillSourceDiffEntry[];
  /** More files differ than `entries` lists; the scan stopped at its limit. */
  truncated?: boolean;
}

export interface Preset {
  id: string;
  name: string;
  description: null | string;
  icon: null | string;
  sort_order: number;
  skill_count: number;
  created_at: number;
  updated_at: number;
}

export interface DiscoveredGroup {
  name: string;
  fingerprint: null | string;
  locations: { id: string; tool: string; found_path: string }[];
  imported: boolean;
  found_at: number;
}

export interface ScanResult {
  tools_scanned: number;
  skills_found: number;
  groups: DiscoveredGroup[];
}

export interface SkillsShSkill {
  id: string;
  skill_id: string;
  name: string;
  source: string;
  installs: number;
}

export interface SyncHealth {
  in_sync: number;
  project_newer: number;
  center_newer: number;
  diverged: number;
  project_only: number;
}

export interface Project {
  id: string;
  name: string;
  path: string;
  workspace_type: "linked" | "project";
  linked_agent_name: null | string;
  supports_skill_toggle: boolean;
  sort_order: number;
  skill_count: number;
  sync_health: SyncHealth;
  created_at: number;
  updated_at: number;
  /** Agents the project deploys to; null means it never chose and uses every available agent. */
  agent_keys: null | string[];
  /** "copy" vendors skills into the project's .agents/skills and links the other agents there. */
  deploy_mode: ProjectDeployMode;
}

export type ProjectDeployMode = "copy" | "link";

export interface ProjectAgentTarget {
  key: string;
  display_name: string;
  enabled: boolean;
  installed: boolean;
  is_custom: boolean;
  /** Part of the project's agent selection. */
  selected: boolean;
  /** Project-relative skills folder, shared by every agent in the group. */
  relative_skills_dir: string;
  /** Every agent reading the folder. */
  agent_names: string[];
}

export type AgentSkipReason =
  | "foreign_link"
  | "not_in_library"
  | "overridden"
  | "real_directory"
  | "shared_dir"
  | "unavailable_agent";

export interface SkippedAgent {
  agent: string;
  reason: AgentSkipReason;
}

export interface SkillAgentChange {
  relative_path: string;
  name: string;
  adds: string[];
  removes: string[];
  skipped: SkippedAgent[];
}

export interface AgentChangePlan {
  skills: SkillAgentChange[];
  /** Skills whose agents were chosen by hand and are left as they are. */
  overridden: number;
}

export interface SkillAgentOutcome {
  relative_path: string;
  name: string;
  added: string[];
  removed: string[];
  skipped: SkippedAgent[];
  failed: { agent: string; error: string }[];
}

export type ConvertAction = "keep_foreign_link" | "keep_mixed_state" | "keep_real_dir" | "relink";

export interface VariantConversion {
  agent: string;
  action: ConvertAction;
}

export interface SkillConversion {
  relative_path: string;
  name: string;
  /** Where the vendored copy comes from; null when it is vendored already. */
  copy_from: null | string;
  variants: VariantConversion[];
}

export interface ConversionOutcome {
  relative_path: string;
  name: string;
  vendored: boolean;
  relinked: string[];
  kept: VariantConversion[];
  failed: { agent: string; error: string }[];
  /** Why the vendored copy could not be written; nothing was relinked. */
  error: null | string;
}

export interface ProjectSkill {
  name: string;
  dir_name: string;
  relative_path: string;
  description: null | string;
  /** SKILL.md frontmatter author, when the skill names one. */
  author: null | string;
  path: string;
  files: string[];
  enabled: boolean;
  agent: string;
  agent_display_name: string;
  tags: string[];
  in_center: boolean;
  sync_status: "center_newer" | "diverged" | "in_sync" | "project_newer" | "project_only";
  center_skill_id: null | string;
  /** The skill's agents were chosen by hand, so bulk agent changes skip it. */
  agents_overridden: boolean;
  /** Relative path of the vendored skill this copy links to, when it links into .agents/skills. */
  alias_of: null | string;
  /** This copy is a vendored copy: real files in .agents/skills, which links from other agents may read. */
  vendored: boolean;
}

export interface ProjectSkillDocument {
  skill_name: string;
  filename: string;
  content: string;
}

// ── Tools ──

export const getToolStatus = () => invoke<ToolInfo[]>("get_tool_status");

export const setToolEnabled = (key: string, enabled: boolean) =>
  invoke<void>("set_tool_enabled", { key, enabled });

export const setAllToolsEnabled = (enabled: boolean) =>
  invoke<void>("set_all_tools_enabled", { enabled });

export const getToolOrder = () => invoke<string[]>("get_tool_order_cmd");

export const setToolOrder = (order: string[]) => invoke<void>("set_tool_order_cmd", { order });

export const setCustomToolPath = (key: string, path: string) =>
  invoke<void>("set_custom_tool_path", { key, path });

export const resetCustomToolPath = (key: string) => invoke<void>("reset_custom_tool_path", { key });

export const setCustomToolProjectPath = (key: string, projectRelativeSkillsDir: null | string) =>
  invoke<void>("set_custom_tool_project_path", {
    key,
    projectRelativeSkillsDir,
  });

export const resetCustomToolProjectPath = (key: string) =>
  invoke<void>("reset_custom_tool_project_path", { key });

export const addCustomTool = (
  key: string,
  displayName: string,
  skillsDir: string,
  projectRelativeSkillsDir?: string,
  icon?: null | string,
) =>
  invoke<void>("add_custom_tool", {
    key,
    displayName,
    skillsDir,
    projectRelativeSkillsDir: projectRelativeSkillsDir ?? null,
    icon: icon ?? null,
  });

export const setCustomToolIcon = (key: string, icon: null | string) =>
  invoke<void>("set_custom_tool_icon", { key, icon });

export const removeCustomTool = (key: string) => invoke<void>("remove_custom_tool", { key });

// ── Skills ──

export const getManagedSkills = () => invoke<ManagedSkill[]>("get_managed_skills");

export const getSkillsForPreset = (presetId: string) =>
  invoke<ManagedSkill[]>("get_skills_for_preset", {
    presetId,
  });

export const getSkillDocument = (skillId: string) =>
  invoke<SkillDocument>("get_skill_document", { skillId });

export const getSourceSkillDocument = (skillId: string) =>
  invoke<SourceSkillDocument>("get_source_skill_document", { skillId });

export const getSkillSourceDiff = (skillId: string) =>
  invoke<SkillSourceDiff>("get_skill_source_diff", { skillId });

export const listSkillFiles = (skillId: string) =>
  invoke<SkillFile[]>("list_skill_files", { skillId });

export const readSkillFile = (skillId: string, relativePath: string) =>
  invoke<SkillFileContent>("read_skill_file", { skillId, relativePath });

export const revealSkillFolder = (skillId: string) =>
  invokeLocal<void>("reveal_skill_folder", { skillId });

export const deleteManagedSkill = (skillId: string) =>
  invoke<void>("delete_managed_skill", { skillId });

export interface BatchDeleteSkillsResult {
  deleted: number;
  failed: string[];
}

export interface InstallLocalResult {
  skill_id: string;
  name: string;
}

export const deleteManagedSkills = (skillIds: string[]) =>
  invoke<BatchDeleteSkillsResult>("delete_managed_skills", { skillIds });

export interface CreateSkillRequest {
  name: string;
  content: { kind: "written"; description: string; instructions: string };
  agents: string[];
  preset: null | string;
  project: null | string;
}

export interface CreateSkillTarget {
  kind: "agent" | "preset" | "project";
  name: string;
  /** Set when the skill was created but could not be applied here. */
  error: null | string;
}

export interface CreateSkillReport {
  skill_id: string;
  name: string;
  path: string;
  targets: CreateSkillTarget[];
  partial: boolean;
}

export const createSkill = (request: CreateSkillRequest) =>
  invoke<CreateSkillReport>("create_skill", { request });

export const installLocal = (sourcePath: string, name?: string) =>
  invoke<InstallLocalResult>("install_local", { sourcePath, name: name || null });

export const installGit = (repoUrl: string, name?: string) =>
  invoke<void>("install_git", { repoUrl, name: name || null });

export interface GitSkillPreview {
  /** Path relative to the resolved scan root, using `/` separators. Stable key. */
  rel_path: string;
  name: string;
  description: null | string;
}

export interface GitPreviewResult {
  temp_dir: string;
  skills: GitSkillPreview[];
}

export interface SkillInstallItem {
  rel_path: string;
  name: string;
}

export const previewGitInstall = (repoUrl: string) =>
  invoke<GitPreviewResult>("preview_git_install", { repoUrl });

export const confirmGitInstall = (repoUrl: string, tempDir: string, items: SkillInstallItem[]) =>
  invoke<void>("confirm_git_install", { repoUrl, tempDir, items });

export const cancelGitPreview = (tempDir: string) =>
  invoke<void>("cancel_git_preview", { tempDir });

export const installFromSkillssh = (source: string, skillId: string) =>
  invoke<void>("install_from_skillssh", { source, skillId });

export const cancelInstall = (key: string) => invoke<boolean>("cancel_install", { key });

export const checkSkillUpdate = (skillId: string, force?: boolean) =>
  invoke<ManagedSkill>("check_skill_update", {
    skillId,
    force: force ?? false,
  });

export const checkAllSkillUpdates = (force?: boolean) =>
  invoke<void>("check_all_skill_updates", {
    force: force ?? false,
  });

export interface UpdateSkillResult {
  skill: ManagedSkill;
  /** False when a monorepo commit didn't touch this skill's subdirectory. */
  content_changed: boolean;
  /**
   * What the update would remove. Non-empty means **nothing was changed** —
   * show these and call again with `removal_approval` if the user accepts.
   */
  pending_removals: PendingRemoval[];
  /**
   * Identifies exactly what `pending_removals` describes. Passing it back
   * approves that list at that revision and nothing else.
   */
  removal_approval: null | string;
}

export interface PendingRemoval {
  /** `"library"`, or the agent key whose deployed copy holds it. */
  location: string;
  path: string;
}

/** `approvedRemovals` carries back `removal_approval` from a declined call. */
export const updateSkill = (skillId: string, approvedRemovals?: null | string) =>
  invoke<UpdateSkillResult>("update_skill", {
    skillId,
    approvedRemovals: approvedRemovals ?? null,
  });

export interface BatchUpdateSkillsResult {
  source_gone?: string[];
  refreshed: number;
  unchanged: number;
  /** Skills left alone because updating would have removed files. */
  held_back: string[];
  failed: string[];
}

export const batchUpdateSkills = (skillIds: string[]) =>
  invoke<BatchUpdateSkillsResult>("batch_update_skills", { skillIds });

export interface ReimportSkillResult {
  skill: ManagedSkill;
  /** Non-empty means nothing was changed — see UpdateSkillResult. */
  pending_removals: PendingRemoval[];
  /** Approves exactly `pending_removals` — see UpdateSkillResult. */
  removal_approval: null | string;
}

export const reimportLocalSkill = (skillId: string, approvedRemovals?: null | string) =>
  invoke<ReimportSkillResult>("reimport_local_skill", {
    skillId,
    approvedRemovals: approvedRemovals ?? null,
  });

export const relinkLocalSkillSource = (
  skillId: string,
  sourcePath: string,
  approvedRemovals?: null | string,
) =>
  invoke<ReimportSkillResult>("relink_local_skill_source", {
    skillId,
    sourcePath,
    approvedRemovals: approvedRemovals ?? null,
  });

export const detachLocalSkillSource = (skillId: string) =>
  invoke<ManagedSkill>("detach_local_skill_source", { skillId });

export interface BatchImportResult {
  imported: number;
  skipped: number;
  errors: string[];
}

export const batchImportFolder = (folderPath: string) =>
  invoke<BatchImportResult>("batch_import_folder", { folderPath });

export const getAllTags = () => invoke<string[]>("get_all_tags");

export const setSkillTags = (skillId: string, tags: string[]) =>
  invoke<void>("set_skill_tags", { skillId, tags });

export const renameTag = (oldName: string, newName: string) =>
  invoke<void>("rename_tag", { oldName, newName });

export const deleteTag = (name: string) => invoke<void>("delete_tag", { name });

// ── Sync ──

export const syncSkillToTool = (skillId: string, tool: string) =>
  invoke<void>("sync_skill_to_tool", { skillId, tool });

export const unsyncSkillFromTool = (skillId: string, tool: string) =>
  invoke<void>("unsync_skill_from_tool", { skillId, tool });

/** For a copy flagged "Edited here" (target status `edited` or
 * `edited_left`): "Use Sync version" (`keepMine` false) or "Keep my edit". */
export const resolveEditedCopy = (skillId: string, tool: string, keepMine: boolean) =>
  invoke<void>("resolve_edited_copy", { skillId, tool, keepMine });

export const getSkillToolToggles = (skillId: string, presetId: string) =>
  invoke<SkillToolToggle[]>("get_skill_tool_toggles", { skillId, presetId });

export const setSkillToolToggle = (
  skillId: string,
  presetId: string,
  tool: string,
  enabled: boolean,
) => invoke<void>("set_skill_tool_toggle", { skillId, presetId, tool, enabled });

// ── Scan ──

export const scanLocalSkills = () => invoke<ScanResult>("scan_local_skills");

export const importExistingSkill = (sourcePath: string, name?: string) =>
  invoke<void>("import_existing_skill", { sourcePath, name: name || null });

export const importAllDiscovered = () => invoke<void>("import_all_discovered");

// ── Browse ──

export const fetchLeaderboard = (board: string) =>
  invoke<SkillsShSkill[]>("fetch_leaderboard", { board });

export const searchSkillssh = (query: string, limit?: number) =>
  invoke<SkillsShSkill[]>("search_skillssh", {
    query,
    limit: limit ?? null,
  });

// ── MCP client registration ──

export interface McpRegistration {
  status: "added" | "unchanged";
  serverName: string;
  configPath: string;
  nextStep: string;
}

/** Register this computer's CLI as an MCP server for Codex or Claude Code. */
export const registerMcpClient = (agentKey: "claude_code" | "codex") =>
  invokeLocal<McpRegistration>("register_mcp_client", { agentKey });

// ── Settings ──

export const getSettings = (key: string) => invoke<null | string>("get_settings", { key });

/** This computer's value even while a host is active. */
export const getLocalSettings = (key: string) =>
  invokeLocal<null | string>("get_settings", { key });

export const setSettings = (key: string, value: string) =>
  invoke<void>("set_settings", { key, value });

export const getCentralRepoPath = () => invoke<string>("get_central_repo_path");

export const getCentralRepoPathOverride = () =>
  invoke<null | string>("get_central_repo_path_override");

export const getCentralRepoPendingPath = () =>
  invoke<null | string>("get_central_repo_pending_path");

export const getCentralRepoWarnings = () => invoke<string[]>("get_central_repo_warnings");

export const setCentralRepoPath = (path?: null | string) =>
  invoke<string>("set_central_repo_path", { path: path ?? null });

export const appExit = () => invoke<void>("app_exit");

export const hideToTray = () => invoke<void>("hide_to_tray");

export const openCentralRepoFolder = () => invoke<void>("open_central_repo_folder");

export interface AppUpdateInfo {
  has_update: boolean;
  current_version: string;
  latest_version: string;
  release_url: string;
}

export const checkAppUpdate = () => invoke<AppUpdateInfo>("check_app_update");

/** Non-null when the app runs from somewhere an in-app update cannot be applied. */
export const updateInstallBlocker = () => invoke<null | string>("update_install_blocker");

export const restartApp = () => invoke<void>("restart_app");

/** Windows installation exits the process; use the shared shutdown boundary first. */
export const installAppUpdate = () => invoke<void>("install_app_update");

export interface DiagnosticInfo {
  app_version: string;
  os: string;
  os_version: string;
  arch: string;
  central_repo_path: string;
  central_repo_path_overridden: boolean;
}

export const getDiagnosticInfo = () => invoke<DiagnosticInfo>("get_diagnostic_info");

export interface LogExcerpt {
  log_path: string;
  excerpt: string;
  line_count: number;
  has_warnings: boolean;
}

export const getRecentLogExcerpt = () => invoke<LogExcerpt>("get_recent_log_excerpt");

export interface LogExportResult {
  zip_path: string;
  file_count: number;
}

export const exportLogsZip = () => invoke<LogExportResult>("export_logs_zip");

export interface PanicInfo {
  timestamp: string;
  message: string;
}

export const checkLastPanic = () => invoke<null | PanicInfo>("check_last_panic");

export const clearLastPanic = () => invoke<void>("clear_last_panic");

/**
 * Diagnostic-only: write a named startup event with elapsed ms (from
 * performance.timeOrigin) into the backend log file. Used to correlate
 * WebView2 boot and frontend boot timing with Rust-side startup logs
 * when debugging slow launches (see issue #153).
 */
export const logStartupEvent = (label: string, elapsedMs: number) =>
  invoke<void>("log_startup_event", { label, elapsedMs: Math.round(elapsedMs) });

// ── Git Backup ──

export type GitUpstreamHealth =
  | "detached"
  | "healthy"
  | "no_remote"
  | "no_upstream"
  | "unrelated_histories";

export interface GitBackupStatus {
  is_repo: boolean;
  remote_url: null | string;
  branch: null | string;
  has_changes: boolean;
  changed_skill_count: number;
  ahead: number;
  behind: number;
  last_commit: null | string;
  last_commit_time: null | string;
  current_snapshot_tag: null | string;
  restored_from_tag: null | string;
  upstream_health: GitUpstreamHealth;
}

/** One commit in the Sync history; any of them can be restored. */
export interface SyncHistoryEntry {
  /** Full commit id; restore takes it. */
  commit: string;
  message: string;
  committed_at: string;
  /** The host that made the commit (empty for old commits). */
  host: string;
}

export interface GitBackupSizeReport {
  total_bytes: number;
  /** `excluded`: oversized and kept out of the backup (§3.6); false = already tracked, warning only. */
  oversized: { name: string; bytes: number; excluded: boolean }[];
  skill_limit_bytes: number;
  repo_warn_bytes: number;
}

export const gitBackupStatus = () => invoke<GitBackupStatus>("git_backup_status");

export const gitBackupFetch = () => invoke<void>("git_backup_fetch");

export const gitBackupInit = () => invoke<void>("git_backup_init");

/** Returns the sanitized URL actually configured (credentials moved to the OS keychain). */
export const gitBackupSetRemote = (url: string) => invoke<string>("git_backup_set_remote", { url });

/** Strip embedded credentials into the OS keychain; returns the URL safe to persist. */
export const gitBackupSanitizeRemoteUrl = (url: string) =>
  invoke<string>("git_backup_sanitize_remote_url", { url });

export interface GithubBackupConnectResult {
  url: string;
  login: string;
  repo_created: boolean;
  /** False when a pre-existing PUBLIC repository was connected. */
  repo_private: boolean;
  remote_has_content: boolean;
}

/** GitHub guided connect (PAT): validates the token, finds or creates the
 * private backup repo, stores the token in the OS keychain, saves the URL. */
export const githubBackupConnect = (token: string, repoName: string) =>
  invoke<GithubBackupConnectResult>("github_backup_connect", { token, repoName });

export interface GithubDeviceFlowStart {
  device_code: string;
  user_code: string;
  verification_uri: string;
  expires_in: number;
  interval: number;
}

export interface GithubDevicePollResult {
  status: "connected" | "pending" | "slow_down";
  result: GithubBackupConnectResult | null;
}

export const githubDeviceFlowStart = () =>
  invoke<GithubDeviceFlowStart>("github_device_flow_start");

/** One poll; on authorization the backend completes the whole connect and the
 * OAuth token never reaches the webview. */
export const githubDeviceFlowPoll = (deviceCode: string, repoName: string) =>
  invoke<GithubDevicePollResult>("github_device_flow_poll", { deviceCode, repoName });

/** Migrate token-in-URL remotes to the OS keychain. Returns the sanitized URL if migrated. */
export const gitBackupMigrateCredentials = () =>
  invoke<null | string>("git_backup_migrate_credentials");

export const gitBackupSizeReport = () => invoke<GitBackupSizeReport>("git_backup_size_report");

/** This machine's device name (§4.3): saved setting or persisted hostname default. */
export const backupDeviceName = () => invoke<string>("backup_device_name");

/** Rename this device; only affects future backups. Returns the sanitized name. */
export const backupSetDeviceName = (name: string) =>
  invoke<string>("backup_set_device_name", { name });

export const gitBackupRemoveRemote = () => invoke<void>("git_backup_remove_remote");

export const gitBackupCommit = (message: string) => invoke<void>("git_backup_commit", { message });

export const gitBackupPush = () => invoke<void>("git_backup_push");

export type MergeChangeKind = "added" | "changed" | "removed";

export interface MergeUpdatedSkill {
  skill_id: string;
  path: string;
  /** Device (commit author) that last touched this skill on the remote. */
  from_device: string;
  kind: MergeChangeKind;
}

/** A preset whose file or skill list the sync changed. */
export interface MergeUpdatedPreset {
  preset_id: string;
  name: string;
  from_device: string;
  kind: MergeChangeKind;
}

/** Outcome of a sync merge (merge-engine design §8). With the default
 * system engine only `engine` is meaningful. */
export interface MergeSummary {
  engine: "object" | "system";
  up_to_date: boolean;
  fast_forward: boolean;
  /** Skills this sync added, changed or removed in the local library. */
  updated: MergeUpdatedSkill[];
  presets: MergeUpdatedPreset[];
  kept_local: string[];
  new_conflicts: string[];
  pending_total: number;
  old_client_warning: null | string;
  legacy_fallback: boolean;
}

export const gitBackupPull = () => invoke<MergeSummary>("git_backup_pull");

/** Outcome of the one-transaction sync (commit → merge → push, with
 * automatic retry when another device pushes concurrently). */
export interface SyncOutcome {
  committed: boolean;
  merge: MergeSummary | null;
  pushed: boolean;
}

export const gitBackupSync = (message: string) =>
  invoke<SyncOutcome>("git_backup_sync", { message });

/** One "needs attention" sync conflict (merge-engine design §4). */
export interface PendingConflict {
  skill_id: string;
  theirs_commit: string;
  theirs_path: null | string;
  detected_at: number;
}

export const gitBackupPendingConflicts = () =>
  invoke<PendingConflict[]>("git_backup_pending_conflicts");

export type ResolveConflictAction = "keep_both" | "keep_local" | "use_remote";

/** Resolve a pending conflict. The state before it stays in the Sync history. */
export const gitBackupResolveConflict = (skillId: string, action: ResolveConflictAction) =>
  invoke<void>("git_backup_resolve_conflict", { skillId, action });

export const gitBackupClone = (url: string) => invoke<void>("git_backup_clone", { url });

export const gitBackupReclone = (url: string) => invoke<void>("git_backup_reclone", { url });

/** The Sync history, newest first. */
export const syncHistory = (limit?: number) =>
  invoke<SyncHistoryEntry[]>("git_backup_history", { limit: limit ?? null });

/** Restore a commit from the Sync history. The state before it is committed
 * first, so the restore can be undone from the history. */
export const gitBackupRestoreVersion = (commit: string) =>
  invoke<void>("git_backup_restore_version", { commit });

// ── Presets ──

export const getPresets = () => invoke<Preset[]>("get_presets");

export const getActivePreset = () => invoke<null | Preset>("get_active_preset");

export const createPreset = (name: string, description?: string, icon?: string) =>
  invoke<Preset>("create_preset", {
    name,
    description: description || null,
    icon: icon || null,
  });

export const updatePreset = (id: string, name: string, description?: string, icon?: string) =>
  invoke<void>("update_preset", {
    id,
    name,
    description: description || null,
    icon: icon || null,
  });

export const deletePreset = (id: string) => invoke<void>("delete_preset", { id });

/** @deprecated v1.16+: clicking a scene no longer applies. Use applyPresetToDefault. */
export const switchPreset = (id: string) => invoke<void>("switch_preset", { id });

export const applyPresetToDefault = (id: string) => invoke<void>("apply_preset_to_default", { id });

/** What switching to a preset takes off the agents, as [skill, agent] pairs. */
export const previewPresetSwitch = (id: string) =>
  invoke<[string, string][]>("preview_preset_switch", { id });

export const addSkillToPreset = (skillId: string, presetId: string) =>
  invoke<void>("add_skill_to_preset", { skillId, presetId });

export const removeSkillFromPreset = (skillId: string, presetId: string) =>
  invoke<void>("remove_skill_from_preset", { skillId, presetId });

export const reorderPresets = (ids: string[]) => invoke<void>("reorder_presets", { ids });

export const reorderProjects = (ids: string[]) => invoke<void>("reorder_projects", { ids });

export const getPresetSkillOrder = (presetId: string) =>
  invoke<string[]>("get_preset_skill_order", { presetId });

export const reorderPresetSkills = (presetId: string, skillIds: string[]) =>
  invoke<void>("reorder_preset_skills", { presetId, skillIds });

// ── Projects ──

export const getProjects = () => invoke<Project[]>("get_projects");

export const addProject = (path: string, deployMode?: ProjectDeployMode) =>
  invoke<Project>("add_project", { path, deployMode: deployMode ?? null });

export const addLinkedWorkspace = (name: string, path: string, disabledPath?: string) =>
  invoke<Project>("add_linked_workspace", {
    name,
    path,
    disabledPath: disabledPath ?? null,
  });

export const removeProject = (id: string) => invoke<void>("remove_project", { id });

/** Shows a workspace's folder in the OS file manager, selecting the folder. */
export const revealProjectFolder = (projectId: string) =>
  invokeLocal<void>("reveal_project_folder", { projectId });

export const scanProjects = (root: string) => invoke<string[]>("scan_projects", { root });

export const getProjectAgentTargets = (projectId: string) =>
  invoke<ProjectAgentTarget[]>("get_project_agent_targets", { projectId });

export const getProjectSkills = (projectId: string) =>
  invoke<ProjectSkill[]>("get_project_skills", { projectId });

export const getProjectSkillDocument = (
  projectId: string,
  skillRelativePath: string,
  agent: string,
) =>
  invoke<ProjectSkillDocument>("get_project_skill_document", {
    projectId,
    skillRelativePath,
    agent,
  });

export const importProjectSkillToCenter = (
  projectId: string,
  skillRelativePath: string,
  agent: string,
) => invoke<void>("import_project_skill_to_center", { projectId, skillRelativePath, agent });

export const exportSkillToProject = (skillId: string, projectId: string, agents?: string[]) =>
  invoke<void>("export_skill_to_project", { skillId, projectId, agents: agents ?? null });

export const updateProjectSkillToCenter = (
  projectId: string,
  skillRelativePath: string,
  agent: string,
) => invoke<void>("update_project_skill_to_center", { projectId, skillRelativePath, agent });

export const updateProjectSkillFromCenter = (
  projectId: string,
  skillRelativePath: string,
  agent: string,
) => invoke<void>("update_project_skill_from_center", { projectId, skillRelativePath, agent });

export const toggleProjectSkill = (
  projectId: string,
  skillRelativePath: string,
  agent: string,
  enabled: boolean,
) => invoke<void>("toggle_project_skill", { projectId, skillRelativePath, agent, enabled });

/** A vendored copy is only deleted with `wholeSkill`, which also removes every link to it. */
export const deleteProjectSkill = (
  projectId: string,
  skillRelativePath: string,
  agent: string,
  wholeSkill = false,
) => invoke<void>("delete_project_skill", { projectId, skillRelativePath, agent, wholeSkill });

export const setProjectAgentKeys = (projectId: string, agentKeys: null | string[]) =>
  invoke<void>("set_project_agent_keys", { projectId, agentKeys });

export const previewProjectAgentChange = (projectId: string, agentKeys: string[]) =>
  invoke<AgentChangePlan>("preview_project_agent_change", { projectId, agentKeys });

export const applyProjectAgentChange = (projectId: string, agentKeys: string[]) =>
  invoke<SkillAgentOutcome[]>("apply_project_agent_change", { projectId, agentKeys });

export const setProjectSkillAgents = (
  projectId: string,
  skillRelativePath: string,
  agentKeys: string[],
) =>
  invoke<SkillAgentOutcome>("set_project_skill_agents", {
    projectId,
    skillRelativePath,
    agentKeys,
  });

export const clearProjectSkillAgents = (projectId: string, skillRelativePath: string) =>
  invoke<SkillAgentOutcome>("clear_project_skill_agents", { projectId, skillRelativePath });

/** A link in a project folder agents no longer deploy to. */
export interface RetiredLink {
  /** Project-relative path of the link. */
  path: string;
  /** Points at a library skill or the vendored copy, so the app may remove it. */
  ours: boolean;
}

export const previewProjectRetiredLinks = (projectId: string) =>
  invoke<RetiredLink[]>("preview_project_retired_links", { projectId });

/** Removes the links that are ours; returns the links still there. */
export const applyProjectRetiredLinks = (projectId: string) =>
  invoke<RetiredLink[]>("apply_project_retired_links", { projectId });

/** Only "link" is accepted; a project reaches copy mode by converting. */
export const setProjectDeployMode = (projectId: string, deployMode: "link") =>
  invoke<void>("set_project_deploy_mode", { projectId, deployMode });

export const previewProjectConvertToCopy = (projectId: string) =>
  invoke<SkillConversion[]>("preview_project_convert_to_copy", { projectId });

export const applyProjectConvertToCopy = (projectId: string) =>
  invoke<ConversionOutcome[]>("apply_project_convert_to_copy", { projectId });

export const slugifySkillNames = (names: string[]) =>
  invoke<string[]>("slugify_skill_names", { names });

// ── Agent Local Workspace ──

export const getGlobalLocalSkills = (agent: string) =>
  invoke<ProjectSkill[]>("get_global_local_skills", { agent });

export const getGlobalLocalSkillDocument = (agent: string, skillRelativePath: string) =>
  invoke<ProjectSkillDocument>("get_global_local_skill_document", { agent, skillRelativePath });

export const importGlobalLocalSkillToCenter = (agent: string, skillRelativePath: string) =>
  invoke<void>("import_global_local_skill_to_center", { agent, skillRelativePath });

export const updateGlobalLocalSkillFromCenter = (agent: string, skillRelativePath: string) =>
  invoke<void>("update_global_local_skill_from_center", { agent, skillRelativePath });

export const deleteGlobalLocalSkill = (agent: string, skillRelativePath: string) =>
  invoke<void>("delete_global_local_skill", { agent, skillRelativePath });

// ── Host file system ──

export interface DirectoryEntry {
  name: string;
  path: string;
  is_dir: boolean;
}

export interface DirectoryListing {
  path: string;
  parent: null | string;
  entries: DirectoryEntry[];
}

/** Folders first, then files, alphabetically; no path lists the home folder. */
export const listDirectory = (path?: string) =>
  invoke<DirectoryListing>("list_directory", { path: path ?? null });

// ── Remote hosts ──

export interface RemoteHost {
  id: string;
  name: string;
  /** `user@host` or an `~/.ssh/config` alias. */
  ssh_target: string;
  /** Explicit CLI path on the remote; null resolves it like `manage-skills` does. */
  cli_path: null | string;
  created_at: number;
  /** Hosts list only: the CLI this app installed there is behind it. */
  update_pending?: boolean;
}

export interface RemoteProbe {
  version: string;
  /** Same version as this app; connecting is refused otherwise. */
  compatible: boolean;
  app_version: string;
}

export type RemoteCliInstallStage = "checking" | "downloading" | "installing";

export interface RemoteCliInstallProgress {
  host_id: string;
  stage: RemoteCliInstallStage;
}

export const remoteHostsList = () => invoke<RemoteHost[]>("remote_hosts_list");

export const remoteHostAdd = (name: string, sshTarget: string, cliPath?: string) =>
  invoke<RemoteHost>("remote_host_add", { name, sshTarget, cliPath: cliPath || null });

export const remoteHostUpdate = (
  hostId: string,
  name: string,
  sshTarget: string,
  cliPath?: string,
) =>
  invoke<RemoteHost>("remote_host_update", { hostId, name, sshTarget, cliPath: cliPath || null });

export const remoteHostRemove = (hostId: string) => invoke<void>("remote_host_remove", { hostId });

// ── Hosts in Sync (each call opens a session of its own) ──

/** A deploy key GitHub didn't take from the app: add it by hand, then prepare again. */
export interface HostSyncPasteKey {
  title: string;
  key: string;
  settings_url: string;
  reason: string;
}

export interface HostSyncPrepared {
  paste: HostSyncPasteKey | null;
  url: null | string;
}

export interface HostSyncLeft {
  /** GitHub refused to delete the key: delete this one under Settings > Deploy keys. */
  delete_key_by_hand: null | string;
  host_reached: boolean;
}

export interface HostSyncState {
  host_id: string;
  name: string;
  key_title: string;
  timer: boolean;
  /** The host's `sync status`, when it answered. */
  status: null | SyncStatus;
  error: null | string;
}

// ── The Sync screen (SID-112) ──

/** A host's Sync state, as `sync status` reports it. */
export type SyncStateKey =
  | "needs_review"
  | "not_set_up"
  | "offline"
  | "paused"
  | "up_to_date"
  | "update_required";

export interface SyncConflict {
  skill_id: string;
  name: string;
  this_host: string;
  other_host: string;
}

/** An instruction or MCP changed on two hosts, recorded in Sync. */
export interface ResourceConflict {
  key: string;
  kind: "instructions" | "mcps";
  name: string;
  /** The host whose version Sync kept, and the host with the other one. */
  this_host: string;
  other_host: string;
}

/** A preset renamed apart from another host's preset with the same name. */
export interface SameNamePreset {
  preset_id: string;
  name: string;
  /** The preset that kept the name. */
  other_id: string;
  other_name: string;
}

export interface EditedCopy {
  skill_id: string;
  name: string;
  agent: string;
  /** The skill left this agent, rather than changed in Sync. */
  left: boolean;
}

export interface SyncStatus {
  state: SyncStateKey;
  reason: null | string;
  host: string;
  remote: null | string;
  last_sync: null | number;
  conflicts: SyncConflict[];
  resource_conflicts: ResourceConflict[];
  same_name_presets: SameNamePreset[];
  edited_here: EditedCopy[];
  version: string;
  format: number;
}

/** One entry of a host's agent log (an `agent_*` audit entry). */
export interface AgentLogEntry {
  id: number;
  ts: number;
  action: string;
  skill_id: null | string;
  skill_name: null | string;
  tool: null | string;
  success: boolean;
  detail: null | string;
}

export interface JoinItem {
  kind: "agent" | "instruction" | "mcp" | "preset" | "skill";
  name: string;
}

export interface JoinPreview {
  remote_empty: boolean;
  local_empty: boolean;
  adds: JoinItem[];
  replaced: JoinItem[];
  active_preset: null | string;
}

/** Arguments of a Sync screen command: ids, names and flags. */
export type SyncCallArgs = Record<string, boolean | null | string>;

/** Run a Sync screen command on this computer (`hostId` null) or on a host. */
export const syncCall = <T>(hostId: null | string, command: string, args: SyncCallArgs = {}) =>
  hostId === null
    ? invokeLocal<T>("sync_screen_call", { command, args })
    : invokeLocal<T>("host_sync_call", { hostId, command, args });

export const hostSyncPreview = (hostId: string) =>
  invokeLocal<JoinPreview>("host_sync_preview", { hostId });

export const hostSyncJoin = (hostId: string) =>
  invokeLocal<{ preview: JoinPreview; timer: { installed: boolean; warning: null | string } }>(
    "host_sync_join",
    { hostId },
  );

export const hostSyncPrepare = (hostId: string, pasted = false) =>
  invokeLocal<HostSyncPrepared>("host_sync_prepare", { hostId, pasted });

export const hostSyncLeave = (hostId: string) =>
  invokeLocal<HostSyncLeft>("host_sync_leave", { hostId });

export const hostSyncStatusAll = () => invokeLocal<HostSyncState[]>("host_sync_status_all");

/** Why a host's Sync is stuck, or null when it is fine. */
export function hostSyncProblem(status: HostSyncState["status"]): null | string {
  if (!status || !["needs_review", "update_required", "offline"].includes(status.state)) {
    return null;
  }

  return status.reason ?? status.state;
}

/** Rejects with the reason the host cannot be used (unreachable, no CLI, not POSIX). */
export const remoteHostProbe = (hostId: string) =>
  invoke<RemoteProbe>("remote_host_probe", { hostId });

/** Install this app's matching CLI on a host; always runs on this computer. */
export const remoteHostInstallCli = (hostId: string) =>
  invokeLocal<RemoteHost>("remote_host_install_cli", { hostId });

// ── Remote session (one live `serve --stdio` connection) ──

/** Who answered on the connected host. */
export interface HostSessionInfo {
  host_id: string;
  version: string;
  os: string;
  arch: string;
  home: string;
  base_dir: string;
}

/**
 * Installs this app's CLI first when the host runs an older one. Rejects when
 * the host is unreachable, has no CLI, or cannot take this version.
 */
export const remoteHostConnect = (hostId: string, select?: boolean) =>
  select === undefined
    ? invoke<HostSessionInfo>("remote_host_connect", { hostId })
    : invoke<HostSessionInfo>("remote_host_connect", { hostId, select });

export const remoteHostDisconnect = (hostId?: string) =>
  invoke<void>("remote_host_disconnect", { hostId: hostId ?? null });

/** Existing app-session connections, without opening a connection or restoring results. */
export const remoteHostRetained = () => invoke<string[]>("remote_host_retained");

export const remoteHostRelease = (hostId: string) =>
  invoke<void>("remote_host_release", { hostId });
