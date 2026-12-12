import { preset, skill } from "../fake-backend/state";
import { expect, test } from "../fixtures";

const git = {
  source_type: "git",
  source_ref: "https://github.com/acme/tools",
  preset_ids: ["writing"],
};

const seed = {
  skills: [skill("a", "first-tool", git), skill("b", "second-tool", git)],
  presets: [preset("writing", "Writing", 0)],
  activePresetId: "writing",
  presetSkillOrder: { writing: ["a", "b"] },
};

test("a folder group discloses hidden selections and a search opens it", async ({
  page,
  backend,
}) => {
  await backend.seed(seed);
  await page.goto("/my-skills");
  await page.getByRole("button", { name: "Grid view", exact: true }).click();
  await page.getByRole("combobox", { name: "Group by" }).selectOption("repository");
  const group = page.getByRole("button", { name: /acme\/tools/ });
  await expect(group).toHaveAttribute("aria-expanded", "false");
  await page.getByRole("button", { name: "Select", exact: true }).click();
  await page.getByRole("button", { name: "Select All", exact: true }).click();
  await expect(page.getByText("(2 not shown)", { exact: false })).toBeVisible();
  await group.click();
  await expect(page.getByText("(2 not shown)", { exact: false })).toHaveCount(0);
  await group.click();
  await page.getByRole("button", { name: "Cancel", exact: true }).click();
  await page.locator("input[spellcheck=false]").first().fill("first tool");
  await expect(page.getByRole("heading", { name: "first-tool", exact: true })).toBeVisible();
  await expect(group).toHaveAttribute("aria-expanded", "true");
});

test("list actions support cancelling deletion and reordering skills by keyboard", async ({
  page,
  backend,
}) => {
  await backend.seed(seed);
  await page.goto("/my-skills");
  await page.getByRole("button", { name: "List view", exact: true }).click();
  const handles = page.getByTitle("Drag to reorder", { exact: true });
  await expect(handles.first()).toHaveAttribute("tabindex", "0");
  const more = page.getByRole("button", { name: "More actions", exact: true }).first();
  await expect(more.locator('xpath=ancestor::*[@role="button"]')).toHaveCount(0);
  await more.click();
  await page.getByRole("button", { name: "Delete", exact: true }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Cancel" }).click();
  expect(await backend.calls("delete_managed_skill")).toHaveLength(0);
  await handles.first().focus();
  await page.keyboard.press("Space");
  await expect(handles.first()).toHaveAttribute("aria-pressed", "true");
  await page.keyboard.press("ArrowDown");
  await expect(page.getByText("Draggable item a was moved over droppable area b")).toBeAttached();
  await page.keyboard.press("Space");
  await expect
    .poll(() => backend.calls("reorder_preset_skills"))
    .toEqual([{ presetId: "writing", skillIds: ["b", "a"] }]);
});

test("the Files tab loads lazily and navigates to referenced documents", async ({
  page,
  backend,
}) => {
  await backend.seed(seed);
  await page.goto("/my-skills");
  await page.getByRole("button", { name: "Grid view", exact: true }).click();
  await page.getByRole("heading", { name: "first-tool", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "first-tool" });
  await expect(dialog.getByText("Library copy.")).toBeVisible();
  expect(await backend.calls("list_skill_files")).toEqual([]);
  await dialog.getByRole("tab", { name: "Files" }).click();
  await dialog.getByRole("button", { name: /notes\.md/ }).click();
  await dialog.getByRole("link", { name: "Overview" }).click();
  await expect(dialog.getByText("Root document")).toBeVisible();
  expect(await backend.calls("read_skill_file")).toEqual([
    { skillId: "a", relativePath: "docs/notes.md" },
    { skillId: "a", relativePath: "SKILL.md" },
  ]);
});

test("an update reports a missing upstream and a watcher refresh does not restart the startup round", async ({
  page,
  backend,
}) => {
  await backend.seed({
    ...seed,
    skills: [skill("a", "first-tool", { ...git, update_status: "source_gone" })],
  });
  await page.goto("/my-skills");
  await page.getByRole("button", { name: "Grid view", exact: true }).click();
  await page.getByRole("button", { name: "More actions", exact: true }).click();
  await page.getByRole("button", { name: "Update", exact: true }).click();
  await expect(page.locator("[data-sonner-toast]").getByText("Upstream removed")).toBeVisible();
  await expect
    .poll(() => backend.calls("check_all_skill_updates"), { timeout: 10000 })
    .toHaveLength(1);
  const reads = (await backend.calls("get_managed_skills")).length;
  await page.clock.install();
  await backend.emit("app-files-changed", {});
  await page.clock.runFor(600);
  await expect
    .poll(async () => (await backend.calls("get_managed_skills")).length)
    .toBeGreaterThan(reads);
  await page.clock.runFor(4000);
  expect(await backend.calls("check_all_skill_updates")).toHaveLength(1);
});

test("About reopens the current release notes and Escape dismisses them", async ({ page }) => {
  await page.goto("/settings/about");
  await page.getByRole("button", { name: "What's new" }).click();
  const notes = page.getByRole("dialog", { name: "What's new" });
  await expect(notes.getByRole("button", { name: "Got it" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(notes).toHaveCount(0);
});
