import { describe, expect, it } from "vitest";

import { countHiddenSelected } from "./selectionVisibility";
import { isSourceExpanded } from "./skillRows";
import type { SkillSourceGroup } from "./skillSource";
import type { ManagedSkill } from "./tauri";

const skill = (id: string): ManagedSkill => ({
  id,
  name: id,
  description: null,
  source_type: "git",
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
  central_path: `/fixture/${id}`,
  enabled: true,
  created_at: 0,
  updated_at: 0,
  status: "ok",
  targets: [],
  preset_ids: [],
  tags: [],
});

const group = (key: string, ids: string[]): SkillSourceGroup => ({
  key,
  label: key,
  kind: "repo",
  count: ids.length,
  skills: ids.map(skill),
});

const repoA = group("repo:a", ["a1", "a2"]);

const repoB = group("repo:b", ["b1", "b2"]);

const single = group("repo:c", ["c1"]);

const build = (groups: SkillSourceGroup[], choices = {}, searching = false) =>
  groups.filter((group) => isSourceExpanded(group, choices, searching));

const renderedSkillIds = (groups: SkillSourceGroup[]) =>
  groups.flatMap((group) => group.skills.map((skill) => skill.id));

describe("isSourceExpanded", () => {
  it("only expands a single skill by default", () =>
    expect(renderedSkillIds(build([repoA, single]))).toEqual(["c1"]));
  it("obeys explicit choices unless searching", () => {
    expect(build([repoA, single], { "repo:a": true, "repo:c": false })).toEqual([repoA]);
    expect(build([repoA, single], { "repo:c": false }, true)).toEqual([repoA, single]);
  });
});

describe("hidden selection, as the toolbar and the delete dialog report it", () => {
  const allIds = new Set(["a1", "a2", "b1", "b2"]);

  it("discloses the skills of a source collapsed after they were picked", () => {
    // Both sources collapsed by the user's own clicks, everything selected.
    const rows = build([repoA, repoB], { "repo:a": false, "repo:b": false });
    expect(renderedSkillIds(rows)).toEqual([]);
    expect(countHiddenSelected(allIds, renderedSkillIds(rows))).toBe(4);
  });

  it("discloses only the collapsed source when the other is open", () => {
    const rows = build([repoA, repoB], { "repo:a": true, "repo:b": false });
    expect(countHiddenSelected(allIds, renderedSkillIds(rows))).toBe(2);
  });

  it("discloses the same number whichever way the selection was made", () => {
    // Select-all swept both sources; picking row by row ends in the same state.
    const rows = build([repoA, repoB], { "repo:a": true, "repo:b": false });
    const sweptUp = countHiddenSelected(allIds, renderedSkillIds(rows));
    const picked = countHiddenSelected(new Set(["b1", "b2"]), renderedSkillIds(rows));
    expect(sweptUp).toBe(2);
    expect(picked).toBe(2);
  });

  it("discloses nothing when grouping is off or a search opens everything", () => {
    const ungrouped = [repoA, repoB];
    expect(countHiddenSelected(allIds, renderedSkillIds(ungrouped))).toBe(0);
    expect(countHiddenSelected(allIds, renderedSkillIds(build([repoA, repoB], {}, true)))).toBe(0);
  });
});
