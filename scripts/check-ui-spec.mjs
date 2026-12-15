// Match the fork's design system. Its type and radius scales differ from upstream.
import { readdirSync, readFileSync } from "node:fs";

const COLOUR_LITERAL_EXCEPTIONS = new Set([
  // Shared amber focus halo on project skill cards and rows.
  "src/components/ProjectSkillCard.tsx",
  "src/components/ProjectSkillRow.tsx",
  // GitHub's diff palette: each light value is paired with a dark: value,
  // and no token covers added/removed line backgrounds.
  "src/components/DocumentDiffViewer.tsx",
  // The welcome dialog's glow and oversized drop shadow.
  "src/components/HelpDialog.tsx",
  // The switch knob's drop shadow: a black alpha that reads the same in both themes.
  "src/components/ToggleSwitch.tsx",
  // A top highlight that only exists in dark mode.
  "src/components/StatusBanner.tsx",
]);

for (const name of readdirSync("src", { recursive: true })) {
  const file = "src/" + name.replaceAll("\\", "/");

  if (!/\.(tsx?|css)$/.test(file) || COLOUR_LITERAL_EXCEPTIONS.has(file)) continue;

  const lines = readFileSync(file, "utf8").split("\n");
  lines.forEach((line, index) => {
    if (/\[[^\]\s"'`]*(?:#[0-9a-fA-F]{3,8}\b|(?:rgba?|hsla?)\()[^\]\s"'`]*\]/.test(line)) {
      console.error(`${file}:${index + 1} Use a theme token instead of a literal color`);
      process.exitCode = 1;
    }
  });
}
