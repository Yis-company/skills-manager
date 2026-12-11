import type { SkillGroup } from "./librarySkillQuery";

export function isSourceExpanded(
  group: SkillGroup,
  openBySource: Record<string, boolean>,
  searching: boolean,
) {
  return searching || (openBySource[group.key] ?? group.skills.length === 1);
}
