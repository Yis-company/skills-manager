import { openUrl } from "@tauri-apps/plugin-opener";
import { GitPullRequest } from "lucide-react";
import { type ReactNode, useEffect, useEffectEvent, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { getErrorMessage } from "../lib/error";
import { invokeHost } from "../lib/hostCall";
import type { ManagedSkill, ProjectAgentTarget } from "../lib/tauri";

interface Props {
  projectId: string;
  hostId: null | string;
  direct: ReactNode;
  locked: boolean;
  skills: ManagedSkill[];
  targets: ProjectAgentTarget[];
}

interface Draft {
  id: string;
  path: string;
  repository: string;
  remote: string;
  base: string;
  base_commit: string;
  branch: string;
  agents: string[];
  skills: string[];
  changes: { id: string; name: string; replace: boolean; warnings: string[]; diff: string }[];
  phase: "checkout" | "committing" | "creating" | "done" | "preparing" | "pushing" | "review";
  tree: string;
  title: string;
  url: null | string;
}

type Request =
  | { action: "discard"; id: string }
  | { action: "prepare"; remote: string; skills: string[]; agents: string[] }
  | {
      action: "publish";
      id: string;
      base_commit: string;
      tree: string;
      title: string;
      replace: string[];
    }
  | { action: "review"; id: string; skills: string[] }
  | { action: "status" };

const primary =
  "app-toolbar-button app-toolbar-button-primary disabled:opacity-50 focus-visible:ring-2";

const secondary =
  "app-toolbar-button app-toolbar-button-secondary disabled:opacity-50 focus-visible:ring-2";

export function SkillWorkflow({ hostId, projectId, direct, locked, skills, targets }: Props) {
  const { t } = useTranslation();
  const key = `project_skill_workflow:${projectId}`;
  const [mode, setMode] = useState<"direct" | "pr">();
  const [busy, setBusy] = useState<"" | "cancelling" | Request["action"]>("");
  const [error, setError] = useState("");
  const [remotes, setRemotes] = useState<string[]>([]);
  const [remote, setRemote] = useState("");
  const [selected, setSelected] = useState<string[]>([]);
  const [agents, setAgents] = useState<string[]>();
  const [search, setSearch] = useState("");
  const [draft, setDraft] = useState<Draft | null>(null);
  const [replace, setReplace] = useState<string[]>([]);
  const [title, setTitle] = useState("");
  const [discard, setDiscard] = useState(false);
  const cancel = useRef(false);
  const heading = useRef<HTMLHeadingElement>(null);
  const available = targets.filter((a) => a.enabled && a.installed);
  const chosen = agents ?? available.filter((a) => a.selected).map((a) => a.key);
  const query = search.trim().toLowerCase();

  const filtered =
    mode === "pr" && !draft ? skills.filter((s) => s.name.toLowerCase().includes(query)) : [];

  const review = draft?.phase === "review";
  const warnings = draft?.changes.flatMap((c) => c.warnings) ?? [];

  const call = (request: Request) =>
    invokeHost<{ draft: Draft | null; remotes?: string[]; notice?: string }>(
      hostId,
      "skill_pr_request",
      {
        projectId,
        request,
      },
    );

  function show(next: Draft | null) {
    setDraft(next);
    setReplace([]);
    setDiscard(false);

    if (next) {
      setSelected(next.skills);
      setAgents(next.agents);
      setRemote(next.remote);
      setTitle(next.title || t("skillPr.defaultTitle", { count: next.changes.length }));
    }
  }

  async function run(request: Request) {
    setBusy(request.action);
    setError("");
    cancel.current = false;

    try {
      const result = await call(request);

      if (result.notice) setError(result.notice);

      if (result.remotes) {
        const names = result.remotes;
        setRemotes(names);
        setRemote(names.length === 1 ? names[0] : "");
      }

      if (cancel.current && result.draft && request.action === "prepare") {
        await call({ action: "discard", id: result.draft.id });
        show(null);
      } else show(result.draft);
    } catch (e) {
      setError(getErrorMessage(e, t("skillPr.failed")));

      if (request.action !== "status") {
        try {
          const status = await call({ action: "status" });
          show(status.draft);

          if (status.draft?.url) setError(status.notice ?? "");
        } catch {
          /* Keep the last known draft while offline. */
        }
      }
    } finally {
      setBusy("");
      heading.current?.focus();
    }
  }

  async function switchMode(next?: "direct" | "pr") {
    setError("");
    setBusy("status");

    try {
      if (next) await invokeHost(hostId, "set_settings", { key, value: next });
      const saved = next ?? (await invokeHost<null | string>(hostId, "get_settings", { key }));
      setMode(saved === "pr" ? "pr" : "direct");

      if (saved === "pr") await run({ action: "status" });
    } catch (e) {
      setError(getErrorMessage(e, t("skillPr.failed")));
    } finally {
      setBusy("");
    }
  }

  const restore = useEffectEvent((saved: null | string) => {
    setMode(saved === "pr" ? "pr" : "direct");

    if (saved === "pr") void run({ action: "status" });
  });

  useEffect(() => {
    let current = true;
    void invokeHost<null | string>(hostId, "get_settings", { key })
      .then((saved) => {
        if (current) restore(saved);
      })
      .catch((e) => {
        if (current) setError(getErrorMessage(e, t("skillPr.failed")));
      });

    return () => {
      current = false;
    };
  }, [key, hostId, t]);

  const toggle = (list: string[], value: string) =>
    list.includes(value) ? list.filter((v) => v !== value) : [...list, value];

  const retry = draft && !["review", "checkout", "preparing"].includes(draft.phase);

  const ready =
    draft &&
    draft.changes.length > 0 &&
    draft.changes.every((c) => !c.replace || replace.includes(c.id));

  const refresh = () => draft && run({ action: "review", id: draft.id, skills: draft.skills });

  return (
    <>
      <div className="app-toolbar">
        <div className="app-segmented" role="group" aria-label={t("skillPr.workflow")}>
          {(["direct", "pr"] as const).map((value) => (
            <button
              key={value}
              aria-pressed={mode === value}
              className={`app-segmented-button focus-visible:ring-2 ${mode === value ? "app-segmented-button-active" : ""}`}
              disabled={!mode || !!busy || locked || mode === value || (!!draft && !draft.url)}
              onClick={() => void switchMode(value)}
            >
              {value === "direct" ? t("skillPr.direct") : t("skillPr.pr")}
            </button>
          ))}
        </div>
        <span role="status" className="text-xs text-muted">
          {busy ? t(`skillPr.${busy}`) : mode === "pr" && t("skillPr.isolated")}
        </span>
        {busy === "prepare" && (
          <button
            className={secondary}
            onClick={() => {
              cancel.current = true;
              setBusy("cancelling");
            }}
          >
            {t("skillPr.cancel")}
          </button>
        )}
      </div>
      {error && (
        <div role="alert" className="break-words text-sm text-danger">
          {error}{" "}
          <button className={secondary} disabled={!!busy} onClick={() => void switchMode()}>
            {t("skillPr.reload")}
          </button>
        </div>
      )}
      {mode === "direct" && direct}
      {mode === "pr" && (
        <section className="app-panel space-y-4 p-4 text-sm">
          <h2 tabIndex={-1} ref={heading} className="app-page-title flex items-center gap-2">
            <GitPullRequest size={18} />
            {draft?.url ? t("skillPr.created") : draft ? t("skillPr.review") : t("skillPr.choose")}
          </h2>
          <fieldset disabled={!!busy} className="min-w-0 space-y-4">
            {!draft ? (
              <>
                <label className="flex items-center gap-2">
                  {t("skillPr.remote")}
                  <select
                    className="app-input"
                    value={remote}
                    onChange={(e) => setRemote(e.target.value)}
                  >
                    <option value="">{t("skillPr.selectRemote")}</option>
                    {remotes.map((name) => (
                      <option key={name}>{name}</option>
                    ))}
                  </select>
                </label>
                {!remotes.length && !busy && <p>{t("skillPr.noRemote")}</p>}
                <fieldset className="flex flex-wrap gap-3">
                  <legend className="app-section-title mb-2">{t("skillPr.agents")}</legend>
                  {available.map((a) => (
                    <label key={a.key}>
                      <input
                        type="checkbox"
                        checked={chosen.includes(a.key)}
                        onChange={() => setAgents(toggle(chosen, a.key))}
                      />{" "}
                      {a.display_name}
                    </label>
                  ))}
                  {!available.length && t("skillPr.noAgents")}
                </fieldset>
                <div className="app-toolbar">
                  <input
                    type="search"
                    className="app-input"
                    aria-label={t("skillPr.search")}
                    placeholder={t("skillPr.search")}
                    value={search}
                    onChange={(e) => setSearch(e.target.value)}
                  />
                  <button className={secondary} onClick={() => setSelected([])}>
                    {t("skillPr.clear", { count: selected.length })}
                  </button>
                </div>
                <div className="max-h-80 divide-y divide-border-subtle overflow-y-auto">
                  {filtered.map((s) => (
                    <label className="flex items-center gap-3 py-2" key={s.id}>
                      <input
                        type="checkbox"
                        disabled={selected.length >= 100 && !selected.includes(s.id)}
                        checked={selected.includes(s.id)}
                        onChange={() => setSelected(toggle(selected, s.id))}
                      />
                      <span className="min-w-0">
                        <strong>{s.name}</strong>
                        <span className="block truncate text-xs text-muted">{s.description}</span>
                      </span>
                    </label>
                  ))}
                  {!filtered.length && t("skillPr.none")}
                </div>
                <button
                  className={primary}
                  disabled={!selected.length || selected.length > 100 || !chosen.length || !remote}
                  onClick={() =>
                    void run({ action: "prepare", skills: selected, agents: chosen, remote })
                  }
                >
                  {t("skillPr.preview", { count: selected.length })}
                </button>
              </>
            ) : (
              <>
                <div className="space-y-1 break-all">
                  <p>
                    <strong>{draft.repository}</strong> · {draft.branch} → {draft.base}{" "}
                    {draft.base_commit.slice(0, 8)}
                  </p>
                  <p className="text-muted">
                    {t("skillPr.agents")} ·{" "}
                    {draft.agents
                      .map((key) => targets.find((a) => a.key === key)?.display_name ?? key)
                      .join(", ")}
                  </p>
                  {(!draft.url || error) && (
                    <p className="select-text font-mono text-xs">{draft.path}</p>
                  )}
                  {!draft.url && (retry || draft.phase === "checkout") && (
                    <p>{t("skillPr.resume")}</p>
                  )}
                </div>
                {!!warnings.length && (
                  <p role="alert" className="app-panel-muted break-all p-3">
                    {t("skillPr.warnings")} {warnings.join(", ")}
                  </p>
                )}
                {draft.url ? (
                  <div className="app-toolbar">
                    <button className={primary} onClick={() => void openUrl(draft.url!)}>
                      {t("skillPr.open")}
                    </button>
                    <button className={secondary} onClick={() => void run({ action: "status" })}>
                      {t("skillPr.reload")}
                    </button>
                  </div>
                ) : (
                  <>
                    {review && !draft.changes.length && (
                      <p role="status">{t("skillPr.identical")}</p>
                    )}
                    {draft.changes.map((c) => (
                      <div key={c.id} className="app-panel-muted p-3">
                        <details open>
                          <summary className="cursor-pointer font-medium">
                            {c.name} · {c.replace ? t("skillPr.update") : t("skillPr.add")}
                          </summary>
                          <pre
                            tabIndex={0}
                            className="my-3 max-h-80 select-text overflow-auto text-xs leading-5"
                          >
                            {c.diff}
                          </pre>
                        </details>
                        {review && (
                          <div className="flex flex-wrap items-center gap-4">
                            {c.replace && (
                              <label>
                                <input
                                  type="checkbox"
                                  checked={replace.includes(c.id)}
                                  onChange={() => setReplace(toggle(replace, c.id))}
                                />{" "}
                                {t("skillPr.replace", { name: c.name })}
                              </label>
                            )}
                            <button
                              className={secondary}
                              onClick={() =>
                                void run(
                                  draft.skills.length === 1
                                    ? { action: "discard", id: draft.id }
                                    : {
                                        action: "review",
                                        id: draft.id,
                                        skills: draft.skills.filter((id) => id !== c.id),
                                      },
                                )
                              }
                            >
                              {t("skillPr.skip", { name: c.name })}
                            </button>
                          </div>
                        )}
                      </div>
                    ))}
                    {(review || retry) && !!draft.changes.length && (
                      <label className="block">
                        {t("skillPr.title")}
                        <input
                          className="app-input mt-2 w-full"
                          disabled={!!retry}
                          value={title}
                          onChange={(e) => setTitle(e.target.value)}
                        />
                      </label>
                    )}
                    <div className="app-toolbar">
                      {draft.phase !== "creating" && (
                        <button className={secondary} onClick={() => void refresh()}>
                          {t("skillPr.refresh")}
                        </button>
                      )}
                      <button className={secondary} onClick={() => setDiscard(true)}>
                        {t("skillPr.discardDraft")}
                      </button>
                      {(review || retry) && (
                        <button
                          className={primary}
                          disabled={!title.trim() || (!retry && !ready)}
                          onClick={() =>
                            void run({
                              action: "publish",
                              id: draft.id,
                              tree: draft.tree,
                              base_commit: draft.base_commit,
                              title,
                              replace: retry ? draft.changes.map((c) => c.id) : replace,
                            })
                          }
                        >
                          {retry ? t("skillPr.retry") : t("skillPr.confirm")}
                        </button>
                      )}
                    </div>
                    {discard && (
                      <div className="app-panel-muted space-y-2 p-3">
                        <p>{t("skillPr.keepRemote")}</p>
                        <button className={secondary} onClick={() => setDiscard(false)}>
                          {t("skillPr.cancel")}
                        </button>{" "}
                        <button
                          className={secondary}
                          onClick={() => void run({ action: "discard", id: draft.id })}
                        >
                          {t("skillPr.discardDraft")}
                        </button>
                      </div>
                    )}
                  </>
                )}
              </>
            )}
          </fieldset>
        </section>
      )}
    </>
  );
}
