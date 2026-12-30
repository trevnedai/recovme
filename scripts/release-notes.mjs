// Writes the text of a GitHub release from CHANGELOG.md.
// Usage: node scripts/release-notes.mjs v0.4.0 > release-notes.md
// Stops when the version has no notes, or they still say "not released yet".
import { readFileSync } from "node:fs";

const version = (process.argv[2] || "").replace(/^v/, "");
const lines = readFileSync(new URL("../CHANGELOG.md", import.meta.url), "utf8").split(/\r?\n/);
const start = lines.findIndex((l) => l === `## ${version}` || l.startsWith(`## ${version} `));
if (!version || start < 0) throw new Error(`CHANGELOG.md has no notes for "${version}"`);
if (/not released/i.test(lines[start])) throw new Error(`CHANGELOG.md still says ${version} is not released yet`);
const next = lines.findIndex((l, i) => i > start && l.startsWith("## "));

// GitHub shows every line break of a release text, so wrapped lines are joined again.
const notes = [];
for (const l of lines.slice(start + 1, next < 0 ? undefined : next)) {
  const last = notes.at(-1);
  if (l && !/^(#|- )/.test(l) && last && !last.startsWith("#")) notes[notes.length - 1] = `${last} ${l.trim()}`;
  else notes.push(l);
}

console.log(`Free, open-source file recovery for Mac and Windows: photos, videos, music, recordings, CCTV and dashcam footage, documents and archives, from memory cards, USB sticks and drives.

**Download:** [recovme.app](https://recovme.app), or the files at the bottom of this page. RecovMe 0.3 and later can also update itself.

- **Mac** (Apple silicon, macOS 11 or later): \`RecovMe_${version}_aarch64.dmg\`, signed and notarized by Apple.
- **Windows** (10 or 11, 64-bit): \`RecovMe_${version}_x64-setup.exe\`. Windows may show a SmartScreen notice; choose More info → Run anyway.

## What's new

${notes.join("\n").trim()}

## Check your download

Get RecovMe only from recovme.app or this page: it reads whole drives, so use the genuine copy. Copies under other names are not made or checked by me.

Compare your file with \`SHA256SUMS.txt\` below: on a Mac run \`shasum -a 256 RecovMe_*.dmg\`, on Windows \`Get-FileHash RecovMe_*-setup.exe\` in PowerShell. The Mac app is also signed with Developer ID "Dhan Denvert Asuncion (GH6TUBY83F)".

100% free: no trial, no limits, no paywall after the scan. Made by Dhan Denvert Asuncion. [All earlier versions](https://github.com/trevnedai/recovme/blob/main/CHANGELOG.md).`);
