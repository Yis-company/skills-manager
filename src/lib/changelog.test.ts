import { describe, expect, it, vi } from "vitest";

import changelogEn from "../../CHANGELOG.md?raw";
import packageJson from "../../package.json?raw";
import {
  type ChangelogEntry,
  compareVersions,
  decideWhatsNew,
  MAX_WHATS_NEW_ENTRIES,
  parseChangelog,
  selectWhatsNew,
} from "./changelog";

it("shows the current fork release and combines all change levels", () => {
  const { version } = JSON.parse(packageJson);
  expect(
    parseChangelog(changelogEn).find((entry) => entry.version === version)?.userFacing,
  ).toBeTruthy();

  const [entry] = parseChangelog(
    "## 1.49.0\n### Minor Changes\n- Added\n### Patch Changes\n- Fixed",
  );

  expect(entry.userFacing).toContain("Added");
  expect(entry.userFacing).toContain("Fixed");
  expect(entry.userFacing).not.toContain("Changes");
});

describe("compareVersions", () => {
  it("compares numerically, not as strings", () => {
    expect(compareVersions("1.9.0", "1.10.0")).toBeLessThan(0);
    expect(compareVersions("1.10.0", "1.9.0")).toBeGreaterThan(0);
    expect(compareVersions("2.0.0", "1.99.99")).toBeGreaterThan(0);
    expect(compareVersions("1.2.3", "1.2.3")).toBe(0);
    expect(compareVersions("1.2.3", "1.2.10")).toBeLessThan(0);
  });
});

function release(version: string, userFacing = `- change in ${version}`): ChangelogEntry {
  return { version, date: "2026-01-01", overview: `- ${version}`, userFacing };
}

describe("selectWhatsNew", () => {
  const entries = [release("1.10.0"), release("1.9.0"), release("1.8.0", "")];

  it("returns releases after lastSeen up to current, newest first, without empty ones", () => {
    expect(selectWhatsNew(entries, "1.10.0", "1.7.0").map((e) => e.version)).toEqual([
      "1.10.0",
      "1.9.0",
    ]);
  });

  it("excludes lastSeen itself and anything newer than current", () => {
    expect(selectWhatsNew(entries, "1.9.0", "1.9.0")).toEqual([]);
    expect(selectWhatsNew(entries, "1.9.0", "1.8.0").map((e) => e.version)).toEqual(["1.9.0"]);
  });

  it("returns only current when lastSeen is null", () => {
    // 1.9.0 has user-facing changes too, so it must be left out explicitly.
    expect(selectWhatsNew(entries, "1.10.0", null).map((e) => e.version)).toEqual(["1.10.0"]);
    expect(selectWhatsNew(entries, "1.9.0", null).map((e) => e.version)).toEqual(["1.9.0"]);
    expect(selectWhatsNew(entries, "1.8.0", null)).toEqual([]);
  });

  it("caps a long jump at the newest MAX_WHATS_NEW_ENTRIES", () => {
    const many = ["1.0.8", "1.0.7", "1.0.6", "1.0.5", "1.0.4", "1.0.3", "1.0.2", "1.0.1"].map((v) =>
      release(v),
    );

    const picked = selectWhatsNew(many, "1.0.8", "1.0.0");
    expect(MAX_WHATS_NEW_ENTRIES).toBe(5);
    expect(picked.map((e) => e.version)).toEqual(["1.0.8", "1.0.7", "1.0.6", "1.0.5", "1.0.4"]);
  });
});

describe("decideWhatsNew", () => {
  const entries = [release("1.3.0"), release("1.2.0", ""), release("1.1.0")];

  const decide = (current: string, lastSeen: null | string, hasLibrary = true) => {
    const loadEntries = vi.fn<() => Promise<ChangelogEntry[]>>().mockResolvedValue(entries);

    return decideWhatsNew({ current, lastSeen, hasLibrary, loadEntries }).then((d) => ({
      ...d,
      versions: d.entries.map((e) => e.version),
      loaded: loadEntries.mock.calls.length > 0,
    }));
  };

  it("shows the new releases after an update and records on close", async () => {
    const d = await decide("1.3.0", "1.1.0");
    expect(d.versions).toEqual(["1.3.0"]);
    expect(d.record).toBe("onClose");
  });

  it("records right away when the skipped releases have nothing user-facing", async () => {
    const d = await decide("1.2.0", "1.1.0");
    expect(d.versions).toEqual([]);
    expect(d.record).toBe("now");
  });

  it("does nothing when the version is unchanged, without loading the changelog", async () => {
    const d = await decide("1.3.0", "1.3.0");
    expect(d).toMatchObject({ versions: [], record: "none", loaded: false });
  });

  it("records the lower version after a downgrade", async () => {
    const d = await decide("1.1.0", "1.3.0");
    expect(d).toMatchObject({ versions: [], record: "now", loaded: false });
  });

  it("treats a missing record with a library as an update from before this dialog", async () => {
    const d = await decide("1.3.0", null, true);
    expect(d.versions).toEqual(["1.3.0"]);
    expect(d.record).toBe("onClose");
  });

  it("treats a missing record with an empty library as a fresh install", async () => {
    const d = await decide("1.3.0", null, false);
    expect(d).toMatchObject({ versions: [], record: "now", loaded: false });
  });
});
