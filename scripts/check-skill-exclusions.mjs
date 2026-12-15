import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";

const paths = execFileSync("git", ["ls-files", "-z", "--", ":(glob).*/skills/*/SKILL.md"], {
  encoding: "utf8",
});

const roots = new Set(
  paths
    .split("\0")
    .filter(Boolean)
    .map((path) => path.split("/")[0]),
);

for (const config of [".oxfmtrc.json", ".oxlintrc.json"]) {
  const { ignorePatterns } = JSON.parse(readFileSync(config, "utf8"));
  const ignored = new Set(ignorePatterns);

  for (const root of roots) {
    if (!ignored.has(`${root}/**`) && !ignored.has(`${root}/skills/**`)) {
      console.error(`${config} is missing ${root}/skills/** in ignorePatterns`);
      process.exitCode = 1;
    }
  }
}
