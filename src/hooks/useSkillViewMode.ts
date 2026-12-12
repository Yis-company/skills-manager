import { useState } from "react";

type SkillViewMode = "grid" | "list" | "matrix";

const key = "skills-manager.skillViewMode";

export function useSkillViewMode() {
  const [view, setView] = useState<SkillViewMode>(() => {
    try {
      const saved = localStorage.getItem(key);

      if (saved === "grid" || saved === "list") return saved;
    } catch {
      /* Storage is optional. */
    }

    return "matrix";
  });

  function select(mode: SkillViewMode) {
    setView(mode);

    try {
      localStorage.setItem(key, mode);
    } catch {
      /* Keep the in-memory preference. */
    }
  }

  return [view, select] as const;
}
