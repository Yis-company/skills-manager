// The fork ships English only. Check literal translation keys against that catalog.
import { readdirSync, readFileSync } from "node:fs";

const catalog = JSON.parse(readFileSync("src/i18n/en.json", "utf8"));

const missing = new Set();

for (const file of readdirSync("src", { recursive: true })) {
  if (!/\.tsx?$/.test(file) || file.includes(".test.")) continue;
  const source = readFileSync(`src/${file}`, "utf8");

  for (const [, key] of source.matchAll(/\bt\(["']([\w.-]+)["']/g)) {
    const parts = key.split(".");
    const last = parts.pop();
    const parent = parts.reduce((node, part) => node?.[part], catalog);

    if (!parent?.[last] && !parent?.[`${last}_other`]) missing.add(key);
  }
}

if (missing.size) {
  console.error("Missing English translations", [...missing]);
  process.exitCode = 1;
}
