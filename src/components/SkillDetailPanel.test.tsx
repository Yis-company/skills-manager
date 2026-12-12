import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
// @vitest-environment jsdom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, type Mock, vi } from "vitest";

import type { ManagedSkill, SkillToolToggle } from "../lib/tauri";
import { SkillDetailPanel } from "./SkillDetailPanel";

const calls: string[] = [];

const count = (command: string) => calls.filter((call) => call === command).length;

const skill: ManagedSkill = {
  id: "demo",
  name: "demo",
  description: null,
  source_type: "local",
  source_ref: null,
  author: null,
  source_ref_resolved: null,
  source_subpath: null,
  source_branch: null,
  source_revision: null,
  remote_revision: null,
  update_status: "local_only",
  last_checked_at: null,
  last_check_error: null,
  central_path: "/fixture/demo",
  enabled: true,
  created_at: 0,
  updated_at: 0,
  status: "ok",
  targets: [],
  preset_ids: ["p1"],
  tags: [],
};

const gitSkill: ManagedSkill = {
  ...skill,
  source_type: "git",
  source_ref: "https://github.com/example/skills",
  source_branch: "main",
  source_subpath: "skills/demo",
  source_revision: "9f2c1e7a44b0c3d5e6f708192a3b4c5d6e7f8091",
  remote_revision: "9f2c1e7a44b0c3d5e6f708192a3b4c5d6e7f8091",
  update_status: "up_to_date",
};

function toggle(tool: string, enabled: boolean, deployed: boolean): SkillToolToggle {
  return { tool, display_name: tool, installed: true, globally_enabled: true, enabled, deployed };
}

// The #384 case: intent and fact disagree in both directions.
const toggles = [
  toggle("codex", true, true),
  toggle("claude_code", true, false),
  toggle("gemini_cli", false, true),
  toggle("opencode", true, false),
];

let container: HTMLDivElement;

let root: Root;

let onToggleTool: Mock<(tool: string, enabled: boolean) => void>;

beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  calls.length = 0;
  mockIPC((command) => {
    calls.push(command);

    return new Promise<never>(() => {});
  });
  container = document.createElement("div");
  document.body.append(container);
  root = createRoot(container);
  onToggleTool = vi.fn<(tool: string, enabled: boolean) => void>();
});

afterEach(async () => {
  await act(async () => root.unmount());
  container.remove();
  clearMocks();
  vi.unstubAllGlobals();
});

async function render(isActivePreset: boolean, target: ManagedSkill = skill) {
  await act(async () =>
    root.render(
      <SkillDetailPanel
        skill={target}
        onClose={() => {}}
        toolToggles={toggles}
        onToggleTool={onToggleTool}
        isActivePreset={isActivePreset}
      />,
    ),
  );
}

function row(name: string): HTMLElement {
  const element = [...document.body.querySelectorAll<HTMLElement>("[data-state]")].find((el) =>
    el.textContent?.includes(name),
  );

  expect(element).toBeDefined();

  return element!;
}

function rowSwitch(name: string): HTMLButtonElement {
  return row(name).querySelector<HTMLButtonElement>("button[role=switch]")!;
}

function tab(label: string): HTMLButtonElement {
  const button = [...document.body.querySelectorAll<HTMLButtonElement>("button[role=tab]")].find(
    (b) => b.textContent === label,
  );

  expect(button).toBeDefined();

  return button!;
}

describe("SkillDetailPanel agent toggles (#384)", () => {
  it("passes the deployed fact through to the rows and the synced count", async () => {
    await render(true);
    expect(row("codex").dataset.state).toBe("deployed");
    expect(row("claude_code").dataset.state).toBe("pending");
    expect(row("gemini_cli").dataset.state).toBe("off");
    // Counts the green rows: only codex is both enabled and deployed. A count
    // from intent would read 3 (three agents are enabled), and a count from
    // deployment alone would read 2 (gemini_cli has files but is turned off).
    expect(document.body.textContent).toContain("On 1 of 4 agents");
  });

  it("deploys a pending row from its pending pill", async () => {
    await render(true);

    const pill = [...row("claude_code").querySelectorAll("button")].find(
      (b) => b.textContent === "Pending sync",
    );

    expect(pill).toBeDefined();
    await act(async () => pill!.click());
    expect(onToggleTool).toHaveBeenCalledWith("claude_code", true);
  });

  it("turns a pending row off from its switch", async () => {
    await render(true);
    expect(rowSwitch("claude_code").getAttribute("aria-checked")).toBe("true");
    await act(async () => rowSwitch("claude_code").click());
    expect(onToggleTool).toHaveBeenCalledWith("claude_code", false);
  });

  it("flips intent from the switch on off and deployed rows", async () => {
    await render(true);
    await act(async () => rowSwitch("gemini_cli").click());
    await act(async () => rowSwitch("codex").click());
    expect(onToggleTool.mock.calls).toEqual([
      ["gemini_cli", true],
      ["codex", false],
    ]);
  });

  it("does not show pending on a preset that is not active", async () => {
    await render(false);
    expect(row("claude_code").dataset.state).toBe("enabled");
    expect(document.body.textContent).not.toContain("Pending sync");
  });
});

describe("SkillDetailPanel source loading", () => {
  it("does not reach for the source on mount, only when its tab is opened", async () => {
    await render(true, gitSkill);
    expect(count("get_skill_document")).toBe(1);
    expect(count("get_source_skill_document")).toBe(0);
    expect(count("get_skill_source_diff")).toBe(0);

    await act(async () => tab("Source").click());
    expect(count("get_source_skill_document")).toBe(1);
    expect(count("get_skill_source_diff")).toBe(0);

    await act(async () => tab("Diff").click());
    expect(count("get_skill_source_diff")).toBe(1);

    // Coming back to a tab does not fetch again.
    await act(async () => tab("Local").click());
    await act(async () => tab("Source").click());
    expect(count("get_source_skill_document")).toBe(1);
  });

  // A check that finds a new revision (or an update) changes the version while
  // the first request may still be out; the older response must not win.
  it.each([
    {
      name: "source",
      tab: "Source",
      command: "get_source_skill_document",
      bump: { remote_revision: "1b2c3d4e5f60718293a4b5c6d7e8f9012a3b4c5d" },
      payload: (label: string) => ({
        skill_id: "demo",
        filename: "SKILL.md",
        content: label,
        source_label: "example/skills",
        revision: label,
      }),
    },
    {
      name: "diff",
      tab: "Diff",
      command: "get_skill_source_diff",
      bump: { remote_revision: "1b2c3d4e5f60718293a4b5c6d7e8f9012a3b4c5d" },
      payload: (label: string) => ({
        skill_id: "demo",
        source_label: "example/skills",
        revision: label,
        entries: [{ relative_path: label, status: "added", content_kind: "binary" }],
      }),
    },
    {
      name: "files",
      tab: "Files",
      command: "list_skill_files",
      bump: { updated_at: 1 },
      payload: (label: string) => [{ relative_path: label, size: 1, executable: false }],
    },
  ])("keeps the current $name result when an older response arrives last", async (c) => {
    const pending: Array<(label: string) => void> = [];
    mockIPC(
      (command) =>
        new Promise((resolve) => {
          if (command === c.command) pending.push((label) => resolve(c.payload(label)));
        }),
    );

    const renderSkill = (target: ManagedSkill) =>
      act(async () =>
        root.render(<SkillDetailPanel skill={target} onClose={() => {}} isActivePreset={false} />),
      );

    await renderSkill(gitSkill);
    await act(async () => tab(c.tab).click());
    await renderSkill({ ...gitSkill, ...c.bump });
    expect(pending).toHaveLength(2);

    await act(async () => pending[1]("new-response"));
    await act(async () => pending[0]("old-response"));
    expect(document.body.textContent).toContain("new-response");
    expect(document.body.textContent).not.toContain("old-response");
  });

  it("lists files only when the Files tab is opened", async () => {
    await render(true, gitSkill);
    expect(count("list_skill_files")).toBe(0);
    await act(async () => tab("Files").click());
    expect(count("list_skill_files")).toBe(1);
  });

  it("resolves a link in an opened file against that file's folder", async () => {
    const reads: string[] = [];
    mockIPC((command, args) => {
      if (command === "list_skill_files")
        return ["SKILL.md", "references/a.md"].map((relative_path) => ({
          relative_path,
          size: 10,
          executable: false,
        }));

      if (command === "read_skill_file" && args && "relativePath" in args) {
        const path = String(args.relativePath);
        reads.push(path);

        return {
          relative_path: path,
          content_kind: "text",
          text: path === "SKILL.md" ? "root" : "[root](../SKILL.md)",
        };
      }

      return null;
    });
    await render(true, gitSkill);
    await act(async () => tab("Files").click());

    const fileRow = [
      ...document.body.querySelectorAll<HTMLButtonElement>(".app-panel button"),
    ].find((b) => b.textContent?.includes("references/a.md"));

    await act(async () => fileRow!.click());
    expect(reads).toEqual(["references/a.md"]);

    // `../SKILL.md` written inside references/a.md is the root SKILL.md.
    await act(async () =>
      document.body.querySelector<HTMLAnchorElement>("a[href='../SKILL.md']")!.click(),
    );
    expect(reads).toEqual(["references/a.md", "SKILL.md"]);
    expect(document.body.textContent).not.toContain("This file is not in the skill");
  });
});

it("labels an upstream removal without offering it as an update", async () => {
  await render(true, { ...gitSkill, update_status: "source_gone" });
  expect(document.body.textContent).toContain("Upstream removed");
  expect(document.body.textContent).not.toContain("Skill content unchanged");
});
