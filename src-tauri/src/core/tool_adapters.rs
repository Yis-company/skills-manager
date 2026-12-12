use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

/// Top-level grouping for sidebar/overview display. Does not affect skill
/// deployment, sync, or any other backend behavior — purely a UI taxonomy.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ToolCategory {
    /// Coding agents (Claude Code, Cursor, Codex, etc.). The default.
    #[default]
    Coding,
    /// Lobster-class personal AI assistants (OpenClaw ecosystem, Hermes Agent).
    Lobster,
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolAdapter {
    pub key: String,
    pub display_name: String,
    pub relative_skills_dir: String,
    pub relative_detect_dir: String,
    /// Additional directories to scan for skills (e.g. plugin/marketplace dirs).
    /// These are only used for discovery, not for deployment.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub additional_scan_dirs: Vec<String>,
    /// When set, overrides the computed skills_dir with this absolute path.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub override_skills_dir: Option<String>,
    /// Whether this is a user-defined custom agent (not built-in).
    #[serde(default)]
    pub is_custom: bool,
    /// When true, scan the skills directory recursively for skill directories
    /// (directories containing SKILL.md) instead of treating immediate children as skills.
    /// Used by tools with nested category directories (e.g., Hermes Agent).
    #[serde(default)]
    pub recursive_scan: bool,
    /// Optional override for the project-level skills path. When `None`, the
    /// project-level path falls back to `relative_skills_dir`. Used by tools
    /// like OpenCode where the global path (`~/.config/opencode/skills`)
    /// differs from the project path (`.opencode/skills`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_relative_skills_dir: Option<String>,
    /// UI grouping. See [`ToolCategory`].
    #[serde(default)]
    pub category: ToolCategory,
}

/// A custom agent, shared by every host in Sync (SID-105). `skills_dir` is
/// relative to home, or empty when the folder is outside home and each host
/// sets its own path (`custom_tool_paths`). Older definitions hold an
/// absolute path until the startup migration splits it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CustomToolDef {
    pub key: String,
    pub display_name: String,
    pub skills_dir: String,
    #[serde(default)]
    pub project_relative_skills_dir: Option<String>,
    #[serde(default)]
    pub category: ToolCategory,
    /// Key into the bundled agent icon set (see `src/lib/agentIcons.ts`),
    /// e.g. "cursor". `None` falls back to the generic globe icon.
    #[serde(default)]
    pub icon: Option<String>,
}

impl ToolAdapter {
    fn home() -> PathBuf {
        dirs::home_dir().expect("Cannot determine home directory")
    }

    fn candidate_paths(relative: &str) -> Vec<PathBuf> {
        let mut candidates = vec![Self::home().join(relative)];

        if let Some(suffix) = relative.strip_prefix(".config/") {
            if let Some(config_dir) = dirs::config_dir() {
                let config_path = config_dir.join(suffix);
                if !candidates.contains(&config_path) {
                    candidates.push(config_path);
                }
            }
        }

        candidates
    }

    fn select_existing_or_default(paths: &[PathBuf]) -> PathBuf {
        paths
            .iter()
            .find(|path| path.exists())
            .cloned()
            .unwrap_or_else(|| paths[0].clone())
    }

    pub fn skills_dir(&self) -> PathBuf {
        if let Some(ref abs) = self.override_skills_dir {
            return PathBuf::from(abs);
        }
        let candidates = Self::candidate_paths(&self.relative_skills_dir);
        Self::select_existing_or_default(&candidates)
    }

    /// Project-relative skills path used when scanning workspaces. Falls back
    /// to `relative_skills_dir` when no project-specific override is set.
    pub fn project_relative_skills_dir(&self) -> &str {
        self.project_relative_skills_dir
            .as_deref()
            .unwrap_or(&self.relative_skills_dir)
    }

    /// Returns all directories to scan for skills: the primary skills_dir plus any additional scan dirs.
    pub fn all_scan_dirs(&self) -> Vec<PathBuf> {
        let mut dirs = vec![self.skills_dir()];
        for c in self.additional_existing_scan_dirs() {
            if !dirs.contains(&c) {
                dirs.push(c);
            }
        }
        dirs
    }

    /// Returns the existing additional discovery roots for this adapter.
    pub fn additional_existing_scan_dirs(&self) -> Vec<PathBuf> {
        let mut dirs = Vec::new();
        for rel in &self.additional_scan_dirs {
            let candidates = Self::candidate_paths(rel);
            for c in candidates {
                if c.exists() && !dirs.contains(&c) {
                    dirs.push(c);
                }
            }
        }
        dirs
    }

    pub fn is_installed(&self) -> bool {
        // A custom agent's definition comes from Sync (SID-105): it is here
        // only when its skills folder's parent exists on this host.
        if self.is_custom {
            return self
                .skills_dir()
                .parent()
                .is_some_and(|parent| !parent.as_os_str().is_empty() && parent.exists());
        }
        // Product decision: when users explicitly provide a skills path (override),
        // we treat the tool as available so sync can proceed without probing vendor install state.
        if self.override_skills_dir.is_some() {
            return true;
        }
        Self::candidate_paths(&self.relative_detect_dir)
            .iter()
            .any(|path| path.exists())
    }

    /// Whether this adapter's skills_dir has been overridden from the default.
    pub fn has_path_override(&self) -> bool {
        self.override_skills_dir.is_some()
    }
}

/// Built-in agents. An agent that reads the shared `.agents/skills` folder by
/// default in a scope (no setting, flag, trust prompt or env var) deploys
/// there in that scope: `~/.agents/skills` globally, `<repo>/.agents/skills`
/// in a project. Every such agent sees one deployment, so none needs its own
/// link, at the cost of toggling a skill for all of them at once. Its native
/// folder stays in `additional_scan_dirs`, so skills installed there still
/// show. Checked against each agent's docs or source on 2026-09-30.
pub fn default_tool_adapters() -> Vec<ToolAdapter> {
    vec![
        ToolAdapter {
            key: "cursor".into(),
            display_name: "Cursor".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".cursor".into(),
            additional_scan_dirs: vec![".cursor/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "claude_code".into(),
            display_name: "Claude Code".into(),
            relative_skills_dir: ".claude/skills".into(),
            relative_detect_dir: ".claude".into(),
            additional_scan_dirs: vec![],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            // oh-my-pi (omp) reads native skills from `~/.omp/agent/skills`
            // and `<repo>/.omp/skills`, and its `agents` provider, on by
            // default, reads `.agents/skills` in both scopes. See
            // `discovery/builtin.ts` and `docs/skills.md` in oh-my-pi.
            key: "omp_agent".into(),
            display_name: "OMP Agent".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".omp/agent".into(),
            additional_scan_dirs: vec![".omp/agent/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            // Codex reads `~/.agents/skills` and `.agents/skills` from the
            // working directory up to the repo root
            // (https://learn.chatgpt.com/docs/build-skills). `~/.codex/skills`
            // still loads but is marked deprecated in
            // `codex-rs/ext/skills/src/host_roots.rs`.
            key: "codex".into(),
            display_name: "Codex".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".codex".into(),
            additional_scan_dirs: vec![".codex/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            // Grok reads user-level skills from `~/.grok/skills/` and
            // `~/.agents/skills/`, and project-level skills from
            // `<repo>/.grok/skills/`; its docs do not list `<repo>/.agents/skills`.
            // See https://docs.x.ai/build/features/skills-plugins-marketplaces
            key: "grok".into(),
            display_name: "Grok".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".grok".into(),
            additional_scan_dirs: vec![".grok/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: Some(".grok/skills".into()),
        },
        ToolAdapter {
            key: "opencode".into(),
            display_name: "OpenCode".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".config/opencode".into(),
            additional_scan_dirs: vec![".config/opencode/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            // Antigravity reads project skills from `.agents/skills`. Globally,
            // `~/.gemini/config/skills` is the only folder its IDE, CLI and 2.0
            // app all read; `~/.gemini/antigravity/skills` is the IDE's legacy
            // one. See https://antigravity.google/docs/skills.
            key: "antigravity".into(),
            display_name: "Antigravity".into(),
            relative_skills_dir: ".gemini/config/skills".into(),
            relative_detect_dir: ".gemini/antigravity".into(),
            additional_scan_dirs: vec![".gemini/antigravity/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: Some(".agents/skills".into()),
        },
        ToolAdapter {
            key: "amp".into(),
            display_name: "Amp".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".config/agents".into(),
            additional_scan_dirs: vec![".config/agents/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "kilo_code".into(),
            display_name: "Kilo Code".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".kilocode".into(),
            // Kilo moved its folder from `.kilocode` to `.kilo`.
            additional_scan_dirs: vec![".kilo/skills".into(), ".kilocode/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "roo_code".into(),
            display_name: "Roo Code".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".roo".into(),
            additional_scan_dirs: vec![".roo/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "goose".into(),
            display_name: "Goose".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".config/goose".into(),
            additional_scan_dirs: vec![".config/goose/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "gemini_cli".into(),
            display_name: "Gemini CLI".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".gemini".into(),
            additional_scan_dirs: vec![".gemini/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "github_copilot".into(),
            display_name: "GitHub Copilot".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".copilot".into(),
            // GitHub Copilot reads `.agents/skills` in both scopes, next to
            // `~/.copilot/skills` and the project's `.github/skills`.
            additional_scan_dirs: vec![".copilot/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "openclaw".into(),
            display_name: "OpenClaw".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".openclaw".into(),
            additional_scan_dirs: vec![".openclaw/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Lobster,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: Some(".openclaw/skills".into()),
        },
        ToolAdapter {
            key: "droid".into(),
            display_name: "Droid".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".factory".into(),
            additional_scan_dirs: vec![".factory/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "windsurf".into(),
            display_name: "Windsurf".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".codeium/windsurf".into(),
            additional_scan_dirs: vec![
                ".codeium/windsurf/skills".into(),
                ".config/devin/skills".into(),
            ],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "trae".into(),
            display_name: "TRAE IDE".into(),
            relative_skills_dir: ".trae/skills".into(),
            relative_detect_dir: ".trae".into(),
            additional_scan_dirs: vec![],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "cline".into(),
            display_name: "Cline".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".cline".into(),
            additional_scan_dirs: vec![],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "deepagents".into(),
            display_name: "Deep Agents".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".deepagents".into(),
            additional_scan_dirs: vec![".deepagents/agent/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "firebender".into(),
            display_name: "Firebender".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".firebender".into(),
            additional_scan_dirs: vec![".firebender/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: Some(".firebender/skills".into()),
        },
        ToolAdapter {
            key: "kimi".into(),
            display_name: "Kimi Code CLI".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".kimi-code".into(),
            additional_scan_dirs: vec![".kimi-code/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "replit".into(),
            display_name: "Replit".into(),
            relative_skills_dir: ".config/agents/skills".into(),
            relative_detect_dir: ".replit".into(),
            additional_scan_dirs: vec![],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: Some(".agents/skills".into()),
        },
        ToolAdapter {
            key: "warp".into(),
            display_name: "Warp".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".warp".into(),
            additional_scan_dirs: vec![],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "augment".into(),
            display_name: "Augment".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".augment".into(),
            additional_scan_dirs: vec![".augment/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "bob".into(),
            display_name: "IBM Bob".into(),
            relative_skills_dir: ".bob/skills".into(),
            relative_detect_dir: ".bob".into(),
            additional_scan_dirs: vec![],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "codebuddy".into(),
            display_name: "CodeBuddy".into(),
            relative_skills_dir: ".codebuddy/skills".into(),
            relative_detect_dir: ".codebuddy".into(),
            additional_scan_dirs: vec![],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "command_code".into(),
            display_name: "Command Code".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".commandcode".into(),
            additional_scan_dirs: vec![".commandcode/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "continue".into(),
            display_name: "Continue".into(),
            relative_skills_dir: ".continue/skills".into(),
            relative_detect_dir: ".continue".into(),
            additional_scan_dirs: vec![],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            // The Cortex Code CLI reads project skills from `.cortex/skills`.
            // See https://docs.snowflake.com/en/user-guide/cortex-code/extensibility.
            key: "cortex".into(),
            display_name: "Cortex Code".into(),
            relative_skills_dir: ".snowflake/cortex/skills".into(),
            relative_detect_dir: ".snowflake/cortex".into(),
            additional_scan_dirs: vec![],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: Some(".cortex/skills".into()),
        },
        ToolAdapter {
            key: "crush".into(),
            display_name: "Crush".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".config/crush".into(),
            additional_scan_dirs: vec![".config/crush/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "iflow".into(),
            display_name: "iFlow CLI".into(),
            relative_skills_dir: ".iflow/skills".into(),
            relative_detect_dir: ".iflow".into(),
            additional_scan_dirs: vec![],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "junie".into(),
            display_name: "Junie".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".junie".into(),
            additional_scan_dirs: vec![".junie/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "kiro".into(),
            display_name: "Kiro CLI".into(),
            relative_skills_dir: ".kiro/skills".into(),
            relative_detect_dir: ".kiro".into(),
            additional_scan_dirs: vec![],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "kode".into(),
            display_name: "Kode".into(),
            relative_skills_dir: ".kode/skills".into(),
            relative_detect_dir: ".kode".into(),
            additional_scan_dirs: vec![],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "mcpjam".into(),
            display_name: "MCPJam".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".mcpjam".into(),
            additional_scan_dirs: vec![".mcpjam/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "mistral_vibe".into(),
            display_name: "Mistral Vibe".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".vibe".into(),
            additional_scan_dirs: vec![".vibe/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: Some(".vibe/skills".into()),
        },
        ToolAdapter {
            key: "mux".into(),
            display_name: "Mux".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".mux".into(),
            // Mux is now Xum, which reads `~/.xum/skills`.
            additional_scan_dirs: vec![".xum/skills".into(), ".mux/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "neovate".into(),
            display_name: "Neovate".into(),
            relative_skills_dir: ".neovate/skills".into(),
            relative_detect_dir: ".neovate".into(),
            additional_scan_dirs: vec![],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "openhands".into(),
            display_name: "OpenHands".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".openhands".into(),
            additional_scan_dirs: vec![".openhands/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            // Pi reads `~/.pi/agent/skills` and `~/.agents/skills` for the user,
            // and `<repo>/.pi/skills` and `<repo>/.agents/skills` for a trusted
            // project. See pi-coding-agent `docs/skills.md`.
            key: "pi".into(),
            display_name: "Pi".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".pi/agent".into(),
            additional_scan_dirs: vec![".pi/agent/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "pochi".into(),
            display_name: "Pochi".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".pochi".into(),
            additional_scan_dirs: vec![".pochi/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "qoder".into(),
            display_name: "Qoder".into(),
            relative_skills_dir: ".qoder/skills".into(),
            relative_detect_dir: ".qoder".into(),
            additional_scan_dirs: vec![],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "qwen_code".into(),
            display_name: "Qwen Code".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".qwen".into(),
            additional_scan_dirs: vec![".qwen/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            // TRAE CN keeps user skills in `~/.trae-cn/skills` but reads project
            // skills from `.trae/skills`, like TRAE. See docs.trae.cn/ide_skills.
            key: "trae_cn".into(),
            display_name: "TRAE CN".into(),
            relative_skills_dir: ".trae-cn/skills".into(),
            relative_detect_dir: ".trae-cn".into(),
            additional_scan_dirs: vec![],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            // https://docs.trae.cn/solo_skills: project skills are read from
            // `.trae/skills`; only the global directory is `~/.trae-cn/skills`.
            project_relative_skills_dir: Some(".trae/skills".into()),
        },
        ToolAdapter {
            key: "zencoder".into(),
            display_name: "Zencoder".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".zencoder".into(),
            additional_scan_dirs: vec![".zencoder/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "zcode".into(),
            display_name: "ZCode".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".zcode".into(),
            additional_scan_dirs: vec![".zcode/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "adal".into(),
            display_name: "AdaL".into(),
            relative_skills_dir: ".adal/skills".into(),
            relative_detect_dir: ".adal".into(),
            additional_scan_dirs: vec![],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "hermes".into(),
            display_name: "Hermes Agent".into(),
            relative_skills_dir: ".hermes/skills".into(),
            relative_detect_dir: ".hermes".into(),
            additional_scan_dirs: vec![],
            override_skills_dir: None,
            category: ToolCategory::Lobster,
            is_custom: false,
            recursive_scan: true,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "qclaw".into(),
            display_name: "QClaw".into(),
            relative_skills_dir: ".qclaw/skills".into(),
            relative_detect_dir: ".qclaw".into(),
            additional_scan_dirs: vec![],
            override_skills_dir: None,
            category: ToolCategory::Lobster,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "easyclaw".into(),
            display_name: "EasyClaw".into(),
            relative_skills_dir: ".easyclaw/skills".into(),
            relative_detect_dir: ".easyclaw".into(),
            additional_scan_dirs: vec![],
            override_skills_dir: None,
            category: ToolCategory::Lobster,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            key: "autoclaw".into(),
            display_name: "AutoClaw".into(),
            relative_skills_dir: ".openclaw-autoclaw/skills".into(),
            relative_detect_dir: ".openclaw-autoclaw".into(),
            additional_scan_dirs: vec![],
            override_skills_dir: None,
            category: ToolCategory::Lobster,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            // WorkBuddy ships two editions with separate data directories, and
            // the directory name *is* the edition: the app reports `overseas`
            // when its config directory contains `workbuddy-ai` and `cn`
            // otherwise. This adapter is the domestic edition, whose user
            // skills live under `~/.workbuddy/` — still the path its
            // Chinese-language documentation describes. The overseas edition
            // is `workbuddy_overseas` below.
            //
            // `skills-marketplace/` is a different thing: a vendor cache that
            // `BuiltinSkillMarketplaceUpdater` wipes and re-extracts wholesale
            // on every marketplace version bump, so anything deployed under it
            // is destroyed on the next update.
            key: "workbuddy".into(),
            display_name: "WorkBuddy".into(),
            relative_skills_dir: ".workbuddy/skills".into(),
            relative_detect_dir: ".workbuddy".into(),
            additional_scan_dirs: vec![],
            override_skills_dir: None,
            category: ToolCategory::Lobster,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            // The overseas edition keeps its data directory in
            // `~/.workbuddy-ai/` and reads user skills from `skills/` beneath
            // it. Deploying to the domestic path instead fails silently: the
            // app reports nothing and the skill never loads (#587).
            //
            // `~/.workbuddy/` also exists on these machines — the app keeps
            // writing its device id and logs there — so the domestic adapter
            // above still reports as detected. The path shown for each agent is
            // what tells the two apart.
            key: "workbuddy_overseas".into(),
            display_name: "WorkBuddy AI".into(),
            relative_skills_dir: ".workbuddy-ai/skills".into(),
            relative_detect_dir: ".workbuddy-ai".into(),
            additional_scan_dirs: vec![],
            override_skills_dir: None,
            category: ToolCategory::Lobster,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            // DeepSeek Harness resolves its home as `$DSH_HOME` or `~/.dsh`
            // (`packages/util/home-paths/src/index.ts`) and scans `skills`
            // beneath it.
            //
            // It also reads the shared `~/.agents/skills` root (`$DSH_AGENTS_HOME`
            // or `~/.agents`), and `<project>/.agents/skills` next to
            // `<project>/.dsh/skills`, so it deploys to the shared folder.
            // Verified against `packages/skill/skill-filesystem/src/index.ts`
            // rather than the README alone.
            key: "deepseek_harness".into(),
            display_name: "DeepSeek Harness".into(),
            relative_skills_dir: ".agents/skills".into(),
            relative_detect_dir: ".dsh".into(),
            additional_scan_dirs: vec![".dsh/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
        ToolAdapter {
            // The GitLab Duo CLI (launched as `glab duo cli`) resolves its
            // config home to `%APPDATA%\GitLab\duo` on Windows,
            // `$GLAB_CONFIG_DIR` or `$XDG_CONFIG_HOME/gitlab/duo` when either
            // is set (GLAB_CONFIG_DIR wins), and `~/.gitlab/duo` otherwise --
            // then scans `skills` beneath it.
            //
            // Adapters resolve paths from the home directory and read no env
            // vars, so `~/.gitlab/duo/skills` is right on Linux and macOS at
            // their defaults and nowhere else. THREE cases need a manual path
            // override, Windows included: there the real location is
            // `%APPDATA%\GitLab\duo`, not `%USERPROFILE%\.gitlab\duo`, so
            // `is_installed()` finds nothing and Duo shows as not installed.
            // Covering that properly needs per-platform adapter paths, which
            // no adapter has today -- tracked separately, do not bolt a
            // GitLab-shaped special case into `candidate_paths`.
            //
            // Duo also reads the shared `~/.agents/skills` root -- the location
            // `glab skills install --global` writes to. Its docs put that behind
            // `--enable-global-skills`, so it is discovery only and a deployment
            // lands in Duo's own directory. This one *is* right
            // on all three platforms: the shared root is `%USERPROFILE%\.agents\skills`
            // on Windows, which is what resolving from the home dir already gives.
            //
            // Its project-level roots are `<repo>/.agents/skills` and
            // `<repo>/skills`. The bare `skills` variant would claim any
            // unrelated directory of that name in a workspace, so the project
            // target is the spec-compliant `.agents/skills`.
            //
            // Paths verified by reading the `AgentSkillsResolver` in the
            // bundled Duo CLI binary, not the documentation.
            key: "gitlab_duo".into(),
            display_name: "GitLab Duo".into(),
            relative_skills_dir: ".gitlab/duo/skills".into(),
            relative_detect_dir: ".gitlab/duo".into(),
            additional_scan_dirs: vec![".agents/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: Some(".agents/skills".into()),
        },
        ToolAdapter {
            // MiniMax Code is an Electron GUI over a bundled local runtime
            // (v3.1.4). Its own skill roots are `~/.minimax/skills` at user
            // level and `<repo>/.minimax/skills` at workspace level — the same
            // relative path, so no project override is needed.
            //
            // One place the two models disagree. The runtime scans
            // `.minimax/skills` in the directory it opened and in every ancestor
            // up to the git root; this app writes into each registered project's
            // own root. They agree when the project root is the repo MiniMax
            // opens. If the app's project is a *subdirectory* of that repo, the
            // runtime started at the repo root never walks down into it.
            //
            // Two directories next to the native root are deliberately not
            // scanned. `~/.minimax/.builtin-skills` is re-seeded from the
            // skills bundled with the app on every start, so anything deployed
            // there would be managed and then silently overwritten.
            // `~/.mavis` is the pre-rename data dir; the app keeps it as a
            // compatibility symlink to `~/.minimax`, so scanning it would list
            // every skill twice.
            //
            // The runtime also reads the shared `~/.agents/skills` root when
            // `skills.external` is on (the default), and warns when one skill
            // appears under two roots. It is listed for discovery only, like
            // `codex`, `github_copilot`, `pi`, `deepseek_harness` and
            // `gitlab_duo`; deployments still land in `.minimax/skills`. The
            // two other compatibility roots it reads, `~/.claude/skills` and
            // `~/.codex/skills`, stay out: those are other agents' private
            // roots, not a shared one.
            //
            // Detection is the data dir, like every other adapter, which means
            // "the app has been launched once", not "the app is installed".
            // Windows needs no platform branch: the macOS and Windows builds
            // share the data-dir code (`os.homedir()/.minimax`, no `%APPDATA%`),
            // so the Windows root is `%USERPROFILE%\.minimax\skills`.
            //
            // Paths verified by reading the bundled runtime's skill-root
            // resolver in both the macOS and the Windows 3.1.4 builds, not the
            // documentation.
            key: "minimax_code".into(),
            display_name: "MiniMax Code".into(),
            relative_skills_dir: ".minimax/skills".into(),
            relative_detect_dir: ".minimax".into(),
            additional_scan_dirs: vec![".agents/skills".into()],
            override_skills_dir: None,
            category: ToolCategory::Coding,
            is_custom: false,
            recursive_scan: false,
            project_relative_skills_dir: None,
        },
    ]
}

/// Read custom tool path overrides from store.
pub fn custom_tool_paths(store: &crate::core::skill_store::SkillStore) -> HashMap<String, String> {
    store
        .get_setting("custom_tool_paths")
        .ok()
        .flatten()
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default()
}

/// Read per-tool project-relative skills path overrides for built-in adapters.
/// Maps tool key -> project-relative path (e.g. `.cursor/skills`). Custom tools
/// store their project path inside [`CustomToolDef`] instead.
pub fn custom_tool_project_paths(
    store: &crate::core::skill_store::SkillStore,
) -> HashMap<String, String> {
    store
        .get_setting("custom_tool_project_paths")
        .ok()
        .flatten()
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default()
}

/// Read user-defined custom tools from store.
pub fn custom_tools(store: &crate::core::skill_store::SkillStore) -> Vec<CustomToolDef> {
    store
        .get_setting("custom_tools")
        .ok()
        .flatten()
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default()
}

fn apply_builtin_path_overrides(
    adapter: &mut ToolAdapter,
    overrides: &HashMap<String, String>,
    project_overrides: &HashMap<String, String>,
) {
    if let Some(path) = overrides.get(&adapter.key) {
        adapter.override_skills_dir = Some(path.clone());
    }

    if let Some(project_path) = project_overrides.get(&adapter.key) {
        adapter.project_relative_skills_dir = Some(project_path.clone());
    }
}

/// Where a shared custom agent's skills go on this host: this host's path
/// for it, else its folder relative to home. Definitions saved before Sync
/// shared them hold an absolute path.
fn custom_skills_dir(ct: &CustomToolDef, overrides: &HashMap<String, String>) -> String {
    if let Some(path) = overrides.get(&ct.key) {
        return path.clone();
    }
    if ct.skills_dir.is_empty() || std::path::Path::new(&ct.skills_dir).is_absolute() {
        return ct.skills_dir.clone();
    }
    ToolAdapter::home()
        .join(&ct.skills_dir)
        .to_string_lossy()
        .to_string()
}

/// `path` relative to home, when it is inside home (SID-105).
pub fn home_relative(path: &str) -> Option<String> {
    let home = dirs::home_dir()?;
    let relative = std::path::Path::new(path).strip_prefix(home).ok()?;
    let relative = relative.to_string_lossy().to_string();
    (!relative.is_empty()).then_some(relative)
}

fn custom_tool_adapter(ct: CustomToolDef, overrides: &HashMap<String, String>) -> ToolAdapter {
    let skills_dir = custom_skills_dir(&ct, overrides);
    ToolAdapter {
        key: ct.key,
        display_name: ct.display_name,
        relative_skills_dir: ct.project_relative_skills_dir.unwrap_or_default(),
        relative_detect_dir: String::new(),
        additional_scan_dirs: vec![],
        override_skills_dir: Some(skills_dir),
        category: ct.category,
        is_custom: true,
        recursive_scan: false,
        project_relative_skills_dir: None,
    }
}

/// Returns all tool adapters: built-in (with path overrides applied) + custom tools.
pub fn all_tool_adapters(store: &crate::core::skill_store::SkillStore) -> Vec<ToolAdapter> {
    let overrides = custom_tool_paths(store);
    let project_overrides = custom_tool_project_paths(store);
    let customs = custom_tools(store);

    let mut adapters: Vec<ToolAdapter> = default_tool_adapters()
        .into_iter()
        .map(|mut adapter| {
            apply_builtin_path_overrides(&mut adapter, &overrides, &project_overrides);
            adapter
        })
        .collect();

    for custom in customs {
        if adapters.iter().any(|adapter| adapter.key == custom.key) {
            continue;
        }
        adapters.push(custom_tool_adapter(custom, &overrides));
    }

    adapters
}

#[allow(dead_code)]
pub fn find_adapter(key: &str) -> Option<ToolAdapter> {
    default_tool_adapters().into_iter().find(|a| a.key == key)
}

/// Find an adapter by key, considering custom tools and path overrides.
pub fn find_adapter_with_store(
    store: &crate::core::skill_store::SkillStore,
    key: &str,
) -> Option<ToolAdapter> {
    let overrides = custom_tool_paths(store);
    let project_overrides = custom_tool_project_paths(store);
    let customs = custom_tools(store);

    if let Some(mut adapter) = default_tool_adapters().into_iter().find(|a| a.key == key) {
        apply_builtin_path_overrides(&mut adapter, &overrides, &project_overrides);
        return Some(adapter);
    }

    customs
        .into_iter()
        .find(|ct| ct.key == key)
        .map(|ct| custom_tool_adapter(ct, &overrides))
}

/// Returns adapters that are installed and not in the disabled list.
pub fn enabled_installed_adapters(
    store: &crate::core::skill_store::SkillStore,
) -> Vec<ToolAdapter> {
    let disabled: Vec<String> = store
        .get_setting("disabled_tools")
        .ok()
        .flatten()
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default();
    all_tool_adapters(store)
        .into_iter()
        .filter(|a| a.is_installed() && !disabled.contains(&a.key))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{
        all_tool_adapters, default_tool_adapters, find_adapter_with_store, CustomToolDef,
        ToolCategory,
    };
    use crate::core::skill_store::SkillStore;

    use tempfile::tempdir;

    #[test]
    fn a_shared_custom_agent_resolves_under_home_and_needs_its_folders_parent() {
        // SID-105: the definition holds a folder relative to home, or none;
        // a host's own path wins, and the agent is installed only when the
        // folder's parent exists.
        let tmp = tempdir().unwrap();
        let store = SkillStore::new(&tmp.path().join("test.db")).unwrap();
        let agent = |key: &str, dir: &str| CustomToolDef {
            key: key.to_string(),
            display_name: key.to_string(),
            skills_dir: dir.to_string(),
            icon: None,
            project_relative_skills_dir: None,
            category: ToolCategory::Coding,
        };
        let agents = [agent("shared", ".agent-x/skills"), agent("elsewhere", "")];
        store
            .set_setting("custom_tools", &serde_json::to_string(&agents).unwrap())
            .unwrap();
        let home = dirs::home_dir().unwrap();
        let shared = find_adapter_with_store(&store, "shared").unwrap();
        assert_eq!(shared.skills_dir(), home.join(".agent-x/skills"));
        let in_home = home.join(".agent-x/skills").to_string_lossy().to_string();
        assert_eq!(
            super::home_relative(&in_home).as_deref(),
            Some(".agent-x/skills")
        );

        let installed = || {
            find_adapter_with_store(&store, "elsewhere")
                .unwrap()
                .is_installed()
        };
        assert!(!installed());
        let own_path = |dir: std::path::PathBuf| {
            let paths = serde_json::json!({ "elsewhere": dir.join("skills") });
            store
                .set_setting("custom_tool_paths", &paths.to_string())
                .unwrap();
        };
        own_path(tmp.path().join("missing"));
        assert!(!installed());
        own_path(tmp.path().to_path_buf());
        assert!(installed());
    }

    #[test]
    fn antigravity_deploys_where_every_variant_reads() {
        let adapter = default_tool_adapters()
            .into_iter()
            .find(|adapter| adapter.key == "antigravity")
            .expect("antigravity adapter should exist");

        // https://antigravity.google/docs/skills: global skills live in
        // `~/.gemini/config/skills`, workspace skills in `.agents/skills`.
        assert_eq!(adapter.relative_skills_dir, ".gemini/config/skills");
        assert_eq!(adapter.project_relative_skills_dir(), ".agents/skills");
        assert!(adapter
            .additional_scan_dirs
            .contains(&".gemini/antigravity/skills".to_string()));
        // Detection still keys off the appDataDir Antigravity creates.
        assert_eq!(adapter.relative_detect_dir, ".gemini/antigravity");
    }

    #[test]
    fn trae_cn_uses_expected_default_paths() {
        let adapter = default_tool_adapters()
            .into_iter()
            .find(|adapter| adapter.key == "trae_cn")
            .expect("trae_cn adapter should exist");

        assert_eq!(adapter.relative_skills_dir, ".trae-cn/skills");
        assert_eq!(adapter.relative_detect_dir, ".trae-cn");
        assert_eq!(
            adapter.project_relative_skills_dir.as_deref(),
            Some(".trae/skills")
        );
        assert_eq!(adapter.project_relative_skills_dir(), ".trae/skills");
    }

    #[test]
    fn workbuddy_editions_use_their_own_skill_paths() {
        let adapters = default_tool_adapters();
        let domestic = adapters
            .iter()
            .find(|adapter| adapter.key == "workbuddy")
            .expect("workbuddy adapter should exist");
        let overseas = adapters
            .iter()
            .find(|adapter| adapter.key == "workbuddy_overseas")
            .expect("workbuddy_overseas adapter should exist");

        assert_eq!(domestic.relative_skills_dir, ".workbuddy/skills");
        assert_eq!(domestic.relative_detect_dir, ".workbuddy");
        assert_eq!(overseas.relative_skills_dir, ".workbuddy-ai/skills");
        assert_eq!(overseas.relative_detect_dir, ".workbuddy-ai");
    }

    #[test]
    fn claude_code_does_not_scan_plugin_marketplaces_by_default() {
        let adapter = default_tool_adapters()
            .into_iter()
            .find(|adapter| adapter.key == "claude_code")
            .expect("claude_code adapter should exist");

        assert!(adapter.additional_scan_dirs.is_empty());
    }

    /// Agents that read `.agents/skills` by default deploy there, and keep
    /// their native folder for discovery. Sources are cited on each adapter.
    #[test]
    fn shared_folder_readers_deploy_there_and_still_discover_their_own() {
        let adapters = default_tool_adapters();
        let adapter = |key: &str| {
            adapters
                .iter()
                .find(|adapter| adapter.key == key)
                .unwrap_or_else(|| panic!("{key} adapter should exist"))
        };
        let shared = ".agents/skills";

        // Both scopes.
        for (key, native) in [
            ("codex", ".codex/skills"),
            ("cursor", ".cursor/skills"),
            ("omp_agent", ".omp/agent/skills"),
            ("opencode", ".config/opencode/skills"),
            ("gemini_cli", ".gemini/skills"),
            ("github_copilot", ".copilot/skills"),
            ("pi", ".pi/agent/skills"),
            ("zcode", ".zcode/skills"),
            ("deepseek_harness", ".dsh/skills"),
        ] {
            let adapter = adapter(key);
            assert_eq!(adapter.relative_skills_dir, shared, "{key} global");
            assert_eq!(
                adapter.project_relative_skills_dir(),
                shared,
                "{key} project"
            );
            assert!(
                adapter.additional_scan_dirs.iter().any(|dir| dir == native),
                "{key} should still discover {native}"
            );
            assert!(!adapter.additional_scan_dirs.iter().any(|dir| dir == shared));
        }

        // Global only: project reading is undocumented or not the repository.
        let grok = adapter("grok");
        assert_eq!(grok.relative_skills_dir, shared);
        assert_eq!(grok.project_relative_skills_dir(), ".grok/skills");

        // Project folders that differ from the global one.
        assert_eq!(
            adapter("trae_cn").project_relative_skills_dir(),
            ".trae/skills"
        );
        assert_eq!(
            adapter("cortex").project_relative_skills_dir(),
            ".cortex/skills"
        );

        // Agents that do not read it, or only behind a setting, keep their own.
        for (key, native) in [
            ("claude_code", ".claude/skills"),
            ("trae", ".trae/skills"),
            ("hermes", ".hermes/skills"),
        ] {
            let adapter = adapter(key);
            assert_eq!(adapter.relative_skills_dir, native, "{key} global");
            assert_eq!(
                adapter.project_relative_skills_dir(),
                native,
                "{key} project"
            );
        }
    }

    #[test]
    fn minimax_code_deploys_to_its_data_dir_and_discovers_the_shared_root() {
        let adapter = default_tool_adapters()
            .into_iter()
            .find(|adapter| adapter.key == "minimax_code")
            .expect("minimax_code adapter should exist");

        assert_eq!(adapter.display_name, "MiniMax Code");
        assert_eq!(adapter.relative_skills_dir, ".minimax/skills");
        assert_eq!(adapter.relative_detect_dir, ".minimax");
        assert!(!adapter.recursive_scan);
        // MiniMax Code reads `<repo>/.minimax/skills` natively — the same
        // relative path as its user-level root — so no project override is
        // needed, and the fallback yields exactly that path. (The adapter's
        // comment above names the one case where this differs from what the
        // runtime scans.)
        assert_eq!(adapter.project_relative_skills_dir, None);
        assert_eq!(adapter.project_relative_skills_dir(), ".minimax/skills");
        // Shared root: discovery only, never a deploy target.
        assert!(adapter
            .additional_scan_dirs
            .contains(&".agents/skills".to_string()));
        assert_eq!(adapter.category, ToolCategory::Coding);
        assert!(!adapter.is_custom);
    }

    #[test]
    fn custom_omp_agent_collision_keeps_builtin_adapter() {
        let tmp = tempdir().unwrap();
        let store = SkillStore::new(&tmp.path().join("test.db")).unwrap();
        let custom_skills = tmp.path().join("custom-skills");
        let custom_project_path = ".custom/skills";
        let custom_tools = vec![
            CustomToolDef {
                key: "omp_agent".to_string(),
                display_name: "Legacy Custom OMP".to_string(),
                skills_dir: tmp
                    .path()
                    .join("legacy-skills")
                    .to_string_lossy()
                    .into_owned(),
                project_relative_skills_dir: Some(".legacy/skills".to_string()),
                category: ToolCategory::Lobster,
                icon: None,
            },
            CustomToolDef {
                key: "custom_agent".to_string(),
                display_name: "Custom Agent".to_string(),
                skills_dir: custom_skills.to_string_lossy().into_owned(),
                project_relative_skills_dir: Some(custom_project_path.to_string()),
                category: ToolCategory::Lobster,
                icon: None,
            },
        ];
        store
            .set_setting(
                "custom_tools",
                &serde_json::to_string(&custom_tools).unwrap(),
            )
            .unwrap();

        let adapters = all_tool_adapters(&store);
        let matching_adapters: Vec<_> = adapters
            .iter()
            .filter(|adapter| adapter.key == "omp_agent")
            .collect();
        assert_eq!(matching_adapters.len(), 1);

        let adapter = matching_adapters[0];
        assert_eq!(adapter.display_name, "OMP Agent");
        assert!(!adapter.is_custom);
        assert_eq!(adapter.category, ToolCategory::Coding);
        assert_eq!(adapter.relative_skills_dir, ".agents/skills");
        assert_eq!(adapter.relative_detect_dir, ".omp/agent");
        assert_eq!(adapter.project_relative_skills_dir(), ".agents/skills");

        let custom_adapter = adapters
            .iter()
            .find(|adapter| adapter.key == "custom_agent")
            .unwrap();
        assert_eq!(custom_adapter.display_name, "Custom Agent");
        assert!(custom_adapter.is_custom);
        assert_eq!(custom_adapter.category, ToolCategory::Lobster);
        assert_eq!(custom_adapter.skills_dir(), custom_skills);
        assert_eq!(
            custom_adapter.project_relative_skills_dir(),
            custom_project_path
        );

        let found = find_adapter_with_store(&store, "omp_agent").unwrap();
        assert_eq!(found.display_name, "OMP Agent");
        assert!(!found.is_custom);
        assert_eq!(found.category, ToolCategory::Coding);
        assert_eq!(found.relative_skills_dir, ".agents/skills");
        assert_eq!(found.relative_detect_dir, ".omp/agent");
        assert_eq!(found.project_relative_skills_dir(), ".agents/skills");
    }

    /// Paths verified against the `AgentSkillsResolver` in the bundled Duo CLI
    /// binary rather than the GitLab docs: the config home is
    /// `$XDG_CONFIG_HOME/gitlab/duo` or `~/.gitlab/duo`, global skills sit in
    /// `skills` beneath it, and `~/.agents/skills` is a second global root.
    #[test]
    fn gitlab_duo_deploys_to_its_config_home_and_discovers_the_shared_root() {
        let adapter = default_tool_adapters()
            .into_iter()
            .find(|adapter| adapter.key == "gitlab_duo")
            .expect("gitlab_duo adapter should exist");

        assert_eq!(adapter.display_name, "GitLab Duo");
        assert_eq!(adapter.relative_skills_dir, ".gitlab/duo/skills");
        assert_eq!(adapter.relative_detect_dir, ".gitlab/duo");
        // Duo's other project root is a bare `<repo>/skills`, which would claim
        // any unrelated directory of that name, so the project target is the
        // spec-compliant one and differs from the global path.
        assert_eq!(adapter.project_relative_skills_dir(), ".agents/skills");
        // Shared root: discovery only, never a deploy target.
        assert!(adapter
            .additional_scan_dirs
            .contains(&".agents/skills".to_string()));
        assert_eq!(adapter.category, ToolCategory::Coding);
        assert!(!adapter.is_custom);
        assert!(!adapter.recursive_scan);
    }
}
