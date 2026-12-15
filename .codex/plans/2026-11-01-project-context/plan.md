# Minimal project context for Skills Manager

Status: Ready for review. Yi confirmed Linear SKI, the five default triage labels, and AGENTS.md. Implementation awaits approval of this concrete draft.

## Recommendation

Initialize only the missing Matt engineering context: one root instruction entry point and three short references. Keep the existing Linear tracker and domain decisions. Preserve the existing Impeccable initialization on its separate branch.

Substantive Yi-authored feature work, releases, an active Linear decision map, and the 2026-11-01 Impeccable commit support recurring engineering context. Yi has confirmed the setup choices below; the recommendation is based on development activity, not dependencies.

## Verified evidence

- Bound checkout: /Users/yitam/Documents/code/ybtam/skills-manager.
- Local main is 54dea85 (2026-09-26), 133 commits behind cached origin/main at 87abe5e (2026-10-24). No remote refresh was performed.
- No .codegraph directory exists. No root AGENTS.md, CLAUDE.md, PRODUCT.md, DESIGN.md or docs/agents directory exists here. Matt setup and triage are installed under .agents/skills.
- pnpm-workspace.yaml only enables an esbuild build; it does not define multiple packages. A single domain context is appropriate.
- Linear team Skills manager (SKI), ID 9b9a4265-8633-4086-b534-3994a6134d7d, already tracks this fork. SKI-18 records Sync decisions, names Yis-company/skills-manager and identifies CONTEXT.md as domain authority: https://linear.app/abrian/issue/SKI-18/find-the-way-to-one-shared-setup-across-hosts-sync
- The Linear label query found ready-for-agent, ready-for-human and five wayfinder labels; needs-triage, needs-info and wontfix were absent.
- CONTEXT.md exists on cached origin/main but not in this old checkout. Preserve that authority rather than creating a competing glossary.
- feature/impeccable-init at 6b22bbc (2026-11-01), based on cached origin/main, already adds PRODUCT.md, .impeccable/config.json with buildPath comp, and live configuration. Its Agents Manager record describes the shared React frontend in Tauri, platform web, host/project/agent scope, protection of local edits, and credential boundaries.
- Impeccable context resolved this bound root and found no product/design record. The other branch is initialized; this checkout is not. Copying its newer claims into this baseline would be misleading.
- Seven unrelated modified files and existing untracked agent-tooling directories were present. Preserve all of them.

## Confirmed decisions and sequence

- Yi confirmed the existing Linear Skills manager (SKI) team as the engineering tracker.
- Yi confirmed all five default triage labels. Their local mapping is included because triage is installed; this task creates no remote labels.
- Yi chose AGENTS.md. Create only that root instruction file and the three references shown below.
- Domain documentation remains single-context and respects the existing CONTEXT.md authority when present.

1. Yi: review the exact four file drafts below through Plannotator. Approval of the concrete draft satisfies the Matt skill's draft-confirmation step and the project planning gate.
2. Codex: after approval, recheck all four destinations for concurrent changes and confirm the bound checkout. If history or conflicts block work, stop and ask.
3. Codex: create exactly the approved four local files, then run the acceptance checks.
4. Codex: report local setup completion and the existing Impeccable branch separately. No merge, publication, or tracker mutation is part of this task.

Review command: plannotator annotate .codex/plans/2026-11-01-project-context/plan.html --gate --json --require-approval --result-file .codex/plans/2026-11-01-project-context/review.json

If changes are requested, revise both plan files and review again with a fresh result path. Do not implement before approval.

## Proposed file contents

These are the exact file contents proposed for approval, incorporating all three confirmed answers.

### AGENTS.md

```markdown
## Agent skills

### Issue tracker

Use Linear Skills manager (SKI). Read docs/agents/issue-tracker.md before fetching or publishing tickets.

### Triage labels

Read docs/agents/triage-labels.md before triaging or marking work ready.

### Domain docs

Use one domain context. Read docs/agents/domain.md before domain exploration or recording terminology and decisions.
```

### docs/agents/issue-tracker.md

```markdown
# Issue tracker

Engineering work lives in Linear, in the Skills manager team (SKI), under Side Projects. Team ID: 9b9a4265-8633-4086-b534-3994a6134d7d.

Use the connected Linear tools. Search existing issues first, then read the relevant issue, project and relations. If access is unavailable, report the limitation and keep a draft until access returns.

When a skill says to fetch a ticket, read it in Linear. When it says to publish, create or update the authorized Linear issue in this team and the relevant existing project. Preserve parent relationships and native blocking dependencies. Verify the saved issue and return its link.

GitHub hosts source and pull requests. Preserve the existing engineering tracker. External PRs are not an automatic triage surface.

Wayfinder maps and decision tickets retain their wayfinder labels, without implementation triage labels. Preserve older SID references in existing ticket history.

For Sync decisions, read:
https://linear.app/abrian/issue/SKI-18/find-the-way-to-one-shared-setup-across-hosts-sync
```

### docs/agents/triage-labels.md

```markdown
# Triage labels

| Role | Linear label | Meaning |
| --- | --- | --- |
| needs-triage | needs-triage | Maintainer needs to evaluate |
| needs-info | needs-info | Waiting on reporter information |
| ready-for-agent | ready-for-agent | Fully specified and ready for an agent |
| ready-for-human | ready-for-human | Requires human implementation or a human-owned decision |
| wontfix | wontfix | Will not be actioned |

At assessment, only ready-for-agent and ready-for-human existed. The other three labels are unprovisioned. Verify availability before applying labels; report missing labels rather than silently creating or substituting them. This setup does not provision remote labels.

Wayfinder maps and decision tickets retain only their established wayfinder labels.
```

### docs/agents/domain.md

```markdown
# Domain documentation

Use one domain context for the application and its shared Rust core.

Before domain exploration, read CONTEXT.md when present: it is the established vocabulary authority. Read relevant docs/adr decisions and the linked Linear map or ticket before proposing changes. Follow GLOSSARY.md or GLOSSARY-MAP.md if deliberately introduced later, preserving the existing authority.

When a referenced file is absent, proceed with repository and tracker evidence. Create domain records only when real terms or decisions are resolved. Setup creates no empty glossary, map or ADR.

Use established terms in discussions, issues, tests and proposals. Surface conflicts with recorded decisions. Record resolved terms in the existing domain document; add an ADR only when warranted.
```

## Deferred and unnecessary

- Impeccable: preserve the existing initialization branch. No duplicate PRODUCT.md, DESIGN.md, workflow default, live config, hook, skill installation or interview here. Integration of that branch is outside this task.
- Domain scaffolding: preserve CONTEXT.md in newer history; do not backport or duplicate it as boilerplate.
- Tracker changes: no labels, tickets, comments or external publication. Three default labels remain unavailable unless separately provisioned; do not claim full triage readiness.
- Application and Git operations: no source edits, redesign, migration, deployment, credentials, merge, rebase, pull, commit, push or worktrees.

## Acceptance

Codex owns the four approved local files and plan artifacts. Yi has settled the tracker, vocabulary and filename; approval of this draft is the remaining gate.

Check that every entry-point reference resolves, tracker routing follows the confirmed answer, triage configuration exists because triage is installed, and domain guidance respects CONTEXT.md without fabricating absent files. Recheck destinations before writing. Compare final status and diff with the baseline: existing source and tooling changes must remain untouched. Run whitespace and focused content checks; application tests are unnecessary for documentation-only changes.

Stop and ask if history or conflicts block work. Completion requires the approved files to exist and pass these checks. Report this checkout and the separate Impeccable branch independently.

## Required approval

The user-supplied AGENTS.md says: “Don't implement until the review is approved.”

.agents/skills/setup-matt-pocock-skills/SKILL.md, Process 3, requires showing the entry-point block and all reference contents: “Let them edit before writing.” The interview is complete; this review confirms the actual drafts.

Impeccable initialization is deliberately deferred in this bound checkout because it already exists on the separate branch. No new product interview, record or configuration is proposed.
