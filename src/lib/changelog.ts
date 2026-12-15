export interface ChangelogEntry {
  version: string;
  date: string;
  /** Markdown of the "Release Overview" section, trimmed; "" when absent. */
  overview: string;
  /** Markdown of the "User-facing" section, trimmed; "" when absent. */
  userFacing: string;
}

/** Settings key holding the last version whose "What's new" the user closed. */
export const WHATS_NEW_SEEN_KEY = "whats_new_seen_version";

/**
 * At most this many releases in one dialog after a multi-version jump. Picked
 * by hand as "enough to cover a few skipped updates without a wall of text",
 * not derived from anything.
 */
export const MAX_WHATS_NEW_ENTRIES = 5;

/** A Changesets release groups each change under Major, Minor or Patch. */
export function parseChangelog(markdown: string): ChangelogEntry[] {
  const entries: ChangelogEntry[] = [];

  for (const section of markdown.split(/^## /m)) {
    const match = /^(\d+\.\d+\.\d+)\s*$/m.exec(section.split("\n", 1)[0]);

    if (!match) continue;

    const userFacing = section
      .slice(match[0].length)
      .replace(/^### (?:Major|Minor|Patch) Changes\s*$/gm, "")
      .replace(/^- \[#\d+\]\(.+?\) \[`[a-f\d]+`\]\(.+?\) Thanks .*?! - /gm, "- ")
      .trim();

    entries.push({ version: match[1], date: "", overview: "", userFacing });
  }

  return entries;
}

/** Compares x.y.z versions numerically: negative when a < b. */
export function compareVersions(a: string, b: string): number {
  const pa = a.split(".").map(Number);
  const pb = b.split(".").map(Number);

  for (let i = 0; i < 3; i++) {
    const diff = (pa[i] || 0) - (pb[i] || 0);

    if (diff !== 0) return diff;
  }

  return 0;
}

/**
 * Releases to show, newest first. With `lastSeen`, everything after it up to
 * `current`, capped at MAX_WHATS_NEW_ENTRIES; without, `current` alone.
 * Releases with no user-facing changes are dropped.
 */
export function selectWhatsNew(
  entries: ChangelogEntry[],
  current: string,
  lastSeen: null | string,
): ChangelogEntry[] {
  return entries
    .filter((entry) => {
      if (!entry.userFacing) return false;

      if (lastSeen === null) return compareVersions(entry.version, current) === 0;

      return (
        compareVersions(entry.version, lastSeen) > 0 && compareVersions(entry.version, current) <= 0
      );
    })
    .sort((a, b) => compareVersions(b.version, a.version))
    .slice(0, MAX_WHATS_NEW_ENTRIES);
}

export interface WhatsNewDecision {
  /** Releases to show; empty means no dialog. */
  entries: ChangelogEntry[];
  /** When to store `current` as seen: right away, once the dialog closes, or not at all. */
  record: "none" | "now" | "onClose";
}

/**
 * Whether to open "What's new" at launch. `loadEntries` is only called when a
 * dialog is possible, so an unchanged version never loads the CHANGELOG chunk.
 * A missing `lastSeen` with a non-empty library means an update from a version
 * that predates this dialog; with an empty library it is a fresh install.
 */
export async function decideWhatsNew({
  current,
  lastSeen,
  hasLibrary,
  loadEntries,
}: {
  current: string;
  lastSeen: null | string;
  hasLibrary: boolean;
  loadEntries: () => Promise<ChangelogEntry[]>;
}): Promise<WhatsNewDecision> {
  if (lastSeen !== null) {
    const order = compareVersions(current, lastSeen);

    if (order === 0) return { entries: [], record: "none" };

    if (order < 0) return { entries: [], record: "now" };
  } else if (!hasLibrary) {
    return { entries: [], record: "now" };
  }

  const entries = selectWhatsNew(await loadEntries(), current, lastSeen);

  return entries.length > 0 ? { entries, record: "onClose" } : { entries: [], record: "now" };
}

export async function loadChangelog() {
  return parseChangelog((await import("../../CHANGELOG.md?raw")).default);
}
