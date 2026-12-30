// The Windows test: installs RecovMe over its last public version and uses it
// through its own window, on virtual drives with made-up files.
//
// It formats drives, so it only runs on GitHub's own test machine (see
// .github/workflows/windows-test.yml). Rows marked "must" stop a release. Nothing
// is tried a second time to turn a failed row green.
import { execFile, execFileSync, spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import * as made from "./files.mjs";
import { Screen } from "./screen.mjs";
import { until, wait, Window } from "./window.mjs";

if (process.env.GITHUB_ACTIONS !== "true" || process.env.RUNNER_ENVIRONMENT !== "github-hosted" || process.platform !== "win32") {
  console.error("This test formats drives. It only runs on GitHub's own Windows machine.");
  process.exit(2);
}

const HERE = import.meta.dirname;
const TEMP = path.join(process.env.RUNNER_TEMP, "recovme-test");
const REPORT = path.resolve("windows-test-report");
const PROGRAM = path.join(process.env.ProgramFiles, "RecovMe");
const HOME = os.homedir(); // where RecovMe saves when nothing else is chosen
const PORT = 9333;
const DAMAGED = ["_Partly damaged (may open with parts missing)", "_Cannot be opened"];
const { OLD_FILE, NEW_FILE, NEW_VERSION } = process.env;
fs.mkdirSync(TEMP, { recursive: true });
fs.mkdirSync(REPORT, { recursive: true });

// ───────────────────────────────────────────────────────────── the report
const rows = [];
/** `how` says what a row went through: only "the app's window" counts as tested for a release. */
async function row(id, must, title, work, how = "the app's window") {
  const r = { id, must, title, how, checks: [], notes: [] };
  rows.push(r);
  console.log(`\n── ${id}: ${title}`);
  const say = (mark, words) => console.log(`   ${mark} ${words}`);
  const t = {
    ok(good, words) {
      r.checks.push({ good: !!good, words });
      say(good ? "ok  " : "FAIL", words);
      return !!good;
    },
    note(words) {
      r.notes.push(words);
      say("note", words);
    },
  };
  const began = Date.now();
  try {
    await work(t);
  } catch (e) {
    t.ok(false, `The test stopped here: ${e.message}`);
    await desktop(`${id}-stopped`);
  }
  r.seconds = Math.round((Date.now() - began) / 1000);
  r.pass = r.checks.length > 0 && r.checks.every((c) => c.good);
}

// ───────────────────────────────────────────────────────────── Windows
const system = (name) => path.join(process.env.SystemRoot, "System32", name);
const POWERSHELL = system("WindowsPowerShell\\v1.0\\powershell.exe");
// The step runs in PowerShell 7, whose list of modules would hide Windows
// PowerShell's own commands from it. Without the list it uses its own.
const PLAIN = Object.fromEntries(Object.entries(process.env).filter(([k]) => k.toLowerCase() !== "psmodulepath"));
function ps(command) {
  return execFileSync(POWERSHELL, ["-NoProfile", "-NonInteractive", "-Command",
    `$ProgressPreference='SilentlyContinue'; [Console]::OutputEncoding=[Text.Encoding]::UTF8; ${command}`], { encoding: "utf8", timeout: 120_000, env: PLAIN }).trim();
}
function script(name, args) {
  return execFileSync(POWERSHELL, ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", path.join(HERE, name),
    ...Object.entries(args).flatMap(([k, v]) => [`-${k}`, String(v)])], { encoding: "utf8", timeout: 240_000, env: PLAIN }).trim();
}
/** The programs with this name that run now, by their full path. */
const running = (name) => ps(`Get-CimInstance Win32_Process -Filter "Name='${name}'" | ForEach-Object { $_.ExecutablePath }`).split(/\r?\n/).filter(Boolean);
/** A picture of the whole screen, for what the window itself can't show. */
async function desktop(name) {
  try {
    ps(`Add-Type -AssemblyName System.Windows.Forms,System.Drawing; $b=[Windows.Forms.SystemInformation]::VirtualScreen; $i=New-Object Drawing.Bitmap $b.Width,$b.Height; [Drawing.Graphics]::FromImage($i).CopyFromScreen($b.Left,$b.Top,0,0,$i.Size); $i.Save('${path.join(REPORT, `${name}-screen.png`)}')`);
  } catch (e) {
    console.log(`   (no picture of the screen: ${e.message.split("\n")[0]})`);
  }
}

class Drive {
  constructor(letter, label, fs_, mb, before = 0) {
    Object.assign(this, { letter, label, fs: fs_, mb, before, file: path.join(TEMP, `${label}.vhd`), root: `${letter}:\\` });
  }
  #do(what, more = {}) { return script("drives.ps1", { Do: what, File: this.file, MB: this.mb, Letter: this.letter, ...more }); }
  make() { this.#do("make", { Fs: this.fs, Label: this.label, Before: this.before }); return this; }
  flush() { this.#do("flush"); }
  format() { this.flush(); this.#do("format", { Fs: this.fs, Label: this.label }); }
  savedCopy() { this.flush(); this.#do("saved-copy"); }
  savedList() { return this.#do("list-saved"); }
  put(rel, data, when) {
    const p = path.join(this.root, rel);
    // Windows refuses to "make" the top folder of a drive, even when it is there.
    if (path.dirname(p) !== this.root) fs.mkdirSync(path.dirname(p), { recursive: true });
    fs.writeFileSync(p, data);
    if (when) fs.utimesSync(p, when, when);
  }
  files() { return walk(this.root).filter((f) => !/^(System Volume Information|\$RECYCLE\.BIN)\\/i.test(f.rel)); }
}

const sha = (data) => createHash("sha256").update(data).digest("hex");
function walk(root) {
  const out = [];
  const go = (dir) => {
    let list = [];
    try { list = fs.readdirSync(dir, { withFileTypes: true }); } catch { return; }
    for (const e of list) {
      const p = path.join(dir, e.name);
      if (e.isDirectory()) go(p);
      else if (e.isFile()) {
        try {
          const s = fs.statSync(p);
          out.push({ rel: path.relative(root, p).normalize("NFC"), name: e.name.normalize("NFC"), size: s.size, when: s.mtimeMs, sha: sha(fs.readFileSync(p)) });
        } catch { /* Windows' own files on the drive can't be read */ }
      }
    }
  };
  go(root);
  return out;
}

// ───────────────────────────────────────────────────────────── RecovMe
let win = null;
function exe() {
  const name = fs.readdirSync(PROGRAM).find((n) => /^recovme\.exe$/i.test(n));
  if (!name) throw new Error(`No RecovMe in ${PROGRAM}`);
  return path.join(PROGRAM, name);
}
const alive = () => running("recovme.exe").length > 0;

async function open() {
  const argument = `--remote-debugging-port=${PORT}`;
  for (const way of ["variable", "policy"]) {
    if (way === "policy") {
      // Some versions of the web view only take the argument from here.
      ps(`$k='HKLM:\\SOFTWARE\\Policies\\Microsoft\\Edge\\WebView2\\AdditionalBrowserArguments'; New-Item -Force $k | Out-Null; Set-ItemProperty $k '${path.basename(exe())}' '${argument}'`);
    }
    spawn(exe(), [], { env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: argument }, detached: true, stdio: "ignore" }).unref();
    try {
      win = await Window.connect(PORT, way === "variable" ? 45 : 60);
      break;
    } catch (e) {
      await desktop(`open-by-${way}`);
      await close();
      if (way === "policy") throw e;
    }
  }
  // Everything the scan tells the window is written down too.
  await win.ask(`(async () => { window.__same = true; window.__news = []; await window.__TAURI__.event.listen("scan-event", (e) => window.__news.push({ ...e.payload, __at: Date.now() })); return true; })()`);
  return win;
}
/** The web view lets go of its port a moment after the window has closed. */
const portFree = () => until(() => fetch(`http://127.0.0.1:${PORT}/json/version`).then(() => false, () => true), { seconds: 15, why: "the old window to be gone" });
/** Closes the window like a press on its X. */
async function close(seconds = 20) {
  win?.close();
  win = null;
  spawnSync(system("taskkill.exe"), ["/IM", "recovme.exe"]);
  try {
    await until(() => !alive(), { seconds, every: 500, why: "RecovMe to close" });
    await portFree();
    return true;
  } catch {
    spawnSync(system("taskkill.exe"), ["/F", "/T", "/IM", "recovme.exe"]);
    await wait(3000);
    return false;
  }
}
const picture = (name) => win.picture(path.join(REPORT, `${name}.png`));

/** Back to the list of drives, then a press on the volume with this name (or on the whole drive that holds it). */
async function choose(label, whole = false) {
  // What a row that stopped halfway may have left behind.
  await win.send("Emulation.clearDeviceMetricsOverride");
  if (await win.shown("#missModal")) {
    await win.click("#missClose");
    await until(async () => !(await win.shown("#missModal")), { why: "the advice to close" });
  }
  if (await win.shown("#modal")) await win.click("#modalOk");
  if (await win.shown("#btnAgain")) await win.click("#btnAgain");
  else if (await win.shown("#btnBack")) await win.click("#btnBack");
  await until(() => win.shown("#viewHome"), { why: "the start screen" });
  const find = () => win.ask(`(() => {
    document.querySelectorAll("[data-test]").forEach((x) => x.removeAttribute("data-test"));
    const row = [...document.querySelectorAll("#drives .drv.vol")].find((x) => x.querySelector(".name").textContent.startsWith(${JSON.stringify(label)}));
    const press = row && ${whole} ? row.closest(".card.disk").querySelector(".drv:not(.vol)") : row;
    if (press) press.dataset.test = "drive";
    return !!row;
  })()`);
  for (let i = 0; i < 3 && !(await find()); i++) {
    await win.click("#btnRefresh");
    await wait(6000);
  }
  await until(async () => {
    if (!(await find())) return false;
    await win.click('[data-test="drive"]', { seconds: 5 });
    return until(() => win.shown("#viewSetup"), { seconds: 5, why: "the drive's page" });
  }, { seconds: 40, why: `the drive ${label}` });
  await wait(900);
}
async function setKinds(kinds) {
  for (let i = 0; i < 14; i++) {
    const now = await win.ask(`[...document.querySelectorAll("#chips .kind")].map((x) => [x.dataset.cat, x.getAttribute("aria-pressed") === "true"])`);
    const wrong = now.find(([cat, on]) => on !== kinds.includes(cat));
    if (!wrong) return;
    await win.click(`#chips [data-cat="${wrong[0]}"]`);
    await wait(150);
  }
  throw new Error("The kinds of file could not be chosen");
}
const ALL_FIVE = ["photos", "videos", "audio", "documents", "archives"];
/** Every option is set through the window; the save folder is the one RecovMe offers. */
async function start({ label, whole = false, kinds = ALL_FIVE, mode = "smart", first }) {
  await choose(label, whole);
  if (first) await until(() => win.shown(first), { seconds: 40, why: first });
  const before = new Set(fs.readdirSync(HOME));
  await setKinds(kinds);
  await win.click(`#modes [data-mode="${mode}"]`);
  await win.ask("window.__news.length = 0; true");
  await win.click("#btnStart", { seconds: 30 });
  await until(async () => {
    if (await win.shown("#modal")) throw new Error(`RecovMe said: ${await win.text("#modalText")}`);
    return (await win.shown("#viewScan")) && (await win.ask("window.__news.length > 0"));
  }, { seconds: 60, why: "the scan to start" });
  const name = await until(() => fs.readdirSync(HOME).find((n) => n.startsWith(whole ? "Recovered - " : `Recovered - ${label}`) && !before.has(n)), { why: "the results folder" });
  return path.join(HOME, name);
}
const news = () => win.ask(`(() => { const p = window.__news.filter((e) => e.type === "progress").at(-1) || {}; return { phase: p.phase, percent: p.percent, files: p.filesFound, over: window.__news.some((e) => e.type === "done" || e.type === "error") }; })()`);
async function finished(seconds = 600) {
  await until(async () => {
    if (await win.shown("#viewDone")) return true;
    if ((await win.shown("#modal")) && (!(await win.shown("#viewScan")) || (await win.ask(`window.__news.some((e) => e.type === "error")`)))) throw new Error(`RecovMe said: ${await win.text("#modalText")}`);
    return false;
  }, { seconds, every: 500, why: "the scan to end" });
  await wait(1500);
  return win.ask(`window.__news.filter((e) => e.type === "done").at(-1)`);
}
/** Deep Scan itself has read this much; the steps after it have a percentage of their own. */
const searched = (percent) => async () => { const n = await news(); return (n.over || (n.phase === "deep" && n.percent >= percent)) && n; };
/** What the window was told about Deep Scan, second by second, and what the search engine wrote for it. */
async function deepProgress(t, id, dir, zero = 0) {
  const told = await win.ask(`(() => {
    const all = window.__news.filter((e) => e.type === "progress"), first = ${zero} || all[0]?.__at || 0;
    return all.map((e) => ({ at: ((e.__at - first) / 1000).toFixed(1), phase: e.phase, percent: e.percent, detail: e.detail }));
  })()`);
  const deep = told.filter((e) => e.phase === "deep");
  t.note(`Deep Scan told the window ${deep.length} times: ${deep.map((e) => `${e.at} s ${e.percent == null ? "no share" : `${e.percent.toFixed(1)}%`} (${e.detail})`).join("; ") || "nothing"}`);
  t.note(`The steps after it: ${told.filter((e) => e.phase === "organize").map((e) => `${e.at} s ${e.percent == null ? "no share" : `${e.percent.toFixed(1)}%`}`).join("; ") || "none"}`);
  const out = path.join(dir, ".recovme", "deep.out");
  if (fs.existsSync(out)) fs.copyFileSync(out, path.join(REPORT, `${id}-deep.out.txt`));
}
/**
 * Follows a Deep Scan from outside the window until end(): about once a second
 * how much the engine has written, what that says, and how long the window takes
 * to answer; and 8 s after Deep Scan began, one look at the window.
 */
function follow(dir) {
  const work = path.join(dir, ".recovme"), zero = Date.now(), lines = [], asked = [];
  const since = () => ((Date.now() - zero) / 1000).toFixed(1);
  const screen = new Screen();
  let on = true, fed = 0, deep = 0, look = null;
  const answer = () => {
    const at = Date.now();
    return win.ask("1").then(() => `${Date.now() - at} ms`, (e) => `no answer (${e.message})`);
  };
  const oneLook = async () => {
    const at = since();
    const responding = new Promise((done) => execFile(POWERSHELL, ["-NoProfile", "-NonInteractive", "-Command", "(Get-Process recovme | ForEach-Object { $_.Responding }) -join ','"],
      { encoding: "utf8", timeout: 20_000, env: PLAIN }, (e, out) => done(e ? `not known (${e.message})` : out.trim())));
    const says = Promise.all([win.text("#statPercent"), win.text("#scanDetail")]).then(([a, b]) => `“${a}”, “${b}” (answered at ${since()} s)`, (e) => `no answer (${e.message})`);
    const shot = picture("A5-after-8-s").then(() => `taken at ${since()} s`, (e) => `none (${e.message})`);
    return `At ${at} s, 8 s into Deep Scan, the window says ${await says}; picture ${await shot}; Windows calls it responding: ${await responding}`;
  };
  const loop = (async () => {
    while (on) {
      const at = since();
      let size = 0;
      try {
        const bytes = fs.readFileSync(path.join(work, "deep.out"));
        size = bytes.length;
        screen.feed(bytes.subarray(fed));
        fed = size;
      } catch { /* not there yet */ }
      try {
        if (!deep && /^PHASE deep/m.test(fs.readFileSync(path.join(work, "status"), "utf8"))) deep = Date.now();
      } catch { /* not there yet */ }
      if (deep && !look && Date.now() - deep >= 8000) look = oneLook();
      const s = screen.sectors();
      const line = `${at} s: ${size} bytes, ${s ? `${s.read}/${s.total} = ${((s.read / s.total) * 100).toFixed(1)}%` : "no sectors"}`;
      const i = lines.push(line) - 1;
      asked.push(answer().then((ms) => { lines[i] = `${line}, window answers in ${ms}`; }));
      await wait(1000);
    }
  })();
  return {
    zero,
    stop() { on = false; },
    async end(t) {
      on = false;
      await loop;
      await Promise.all(asked);
      t.note(`From outside the window: ${lines.join("; ")}`);
      t.note(look ? await look : "Deep Scan was not followed for 8 s, so there is no look at the window");
    },
  };
}
const phases = () => win.ask(`[...new Set(window.__news.filter((e) => e.type === "progress").map((e) => e.phase))]`);

// ───────────────────────────────────────────────────────────── the results folder
const user = os.userInfo().username.toLowerCase();
/** Who may change what is in a folder, besides Windows and its administrators. */
function othersMayWrite(dir) {
  const out = execFileSync(system("icacls.exe"), [dir], { encoding: "utf8" });
  return out.split(/\r?\n/).map((l) => l.replace(dir, "").trim()).filter((l) => /:\(/.test(l))
    .filter((l) => !/^(NT AUTHORITY\\SYSTEM|BUILTIN\\Administrators|CREATOR OWNER):/i.test(l))
    .filter((l) => /\((F|M|W|RX,W|WD|AD)\)/.test(l));
}
function canRename(dir) {
  try {
    fs.renameSync(dir, `${dir} x`);
    fs.renameSync(`${dir} x`, dir);
    return true;
  } catch {
    return false;
  }
}
/** Writes into a folder as a program without administrator rights would. */
async function plainProgramCanWrite(dir) {
  const file = path.join(dir, "written by another program.txt");
  spawnSync(system("runas.exe"), ["/trustlevel:0x20000", `${system("cmd.exe")} /c echo test> "${file}"`], { timeout: 20_000 });
  try {
    await until(() => fs.existsSync(file), { seconds: 6, why: "the file" });
    fs.rmSync(file, { force: true });
    return true;
  } catch {
    return false;
  }
}

/** A scan that found files can still say that one of its engines failed. */
function noProblem(t, s) {
  const bad = (s.notes || []).filter((n) => /stopped because of a problem|couldn't read/i.test(n));
  t.ok(!bad.length, bad.length ? `RecovMe says: ${bad.join(" / ")}` : "No engine stopped because of a problem");
}
/** The numbers on the results screen against the folders on the drive. */
async function checkResults(t, s, dir) {
  noProblem(t, s);
  const found = walk(dir);
  const damaged = found.filter((f) => DAMAGED.some((d) => f.rel.startsWith(`${d}\\`)));
  const head = await win.text("#healthShare"), words = await win.text("#healthText");
  if (s.healthChecked) {
    const [good, all] = (words.match(/^([\d.,]+) of ([\d.,]+)/) || []).slice(1).map((n) => +n.replace(/\D/g, ""));
    t.ok(all === s.healthChecked && all - good === damaged.length, `The screen says ${good} of ${all} files open, and the damaged folders hold ${damaged.length}`);
    t.ok(head === `${Math.floor((good / all) * 100)}%`, `The share on the screen is ${head}`);
  }
  t.ok((await win.text("#donePlain")).replace(/\D/g, "") === String(s.total), `The big number is ${s.total}`);
  return { found, damaged };
}

// ───────────────────────────────────────────────────────────── what opens outside the window
const SHELL = "(New-Object -ComObject Shell.Application).Windows()";
const folders = () => ps(`${SHELL} | ForEach-Object { $_.Document.Folder.Self.Path }`).split(/\r?\n/).filter(Boolean);
/** A press on something must open this folder in Explorer. The Explorer window is closed again. */
async function opensFolder(t, css, isIt, words) {
  await win.click(css);
  try {
    const where = await until(() => folders().find((f) => isIt(f.normalize("NFC"))), { seconds: 25, every: 1000, why: "Explorer" });
    t.ok(true, `${words}: …${where.slice(-40)}`);
  } catch {
    t.ok(false, `${words} (open now: ${folders().join(", ") || "none"})`);
  }
}
async function closeFolders() {
  ps(`@(${SHELL}) | ForEach-Object { $_.Quit() }`);
  await win.send("Page.bringToFront");
}
/** The advice under the results, and that its button does what it says. */
async function nextButton(t, expected) {
  // After a scan that brought files back, the advice waits behind "Still Missing Something?".
  if ((await win.shown("#btnMissing")) && !(await win.shown("#missModal"))) {
    await win.click("#btnMissing");
    await until(() => win.shown("#missModal"), { why: "the advice" });
  }
  const words = (await win.shown("#btnTryAgain")) ? await win.text("#btnTryAgain") : "";
  if (expected) t.ok(words === expected, `The button says “${words}”`);
  if (!words) return t.note("No button is shown: everything RecovMe can search was searched");
  await win.click("#btnTryAgain");
  await until(() => win.shown("#viewSetup"), { why: "the choices" });
  const kinds = await win.ask(`[...document.querySelectorAll("#chips [aria-pressed=true]")].map((x) => x.dataset.cat).join()`);
  const mode = await win.ask(`document.querySelector("#modes [aria-checked=true]").dataset.mode`);
  const whole = await win.ask(`document.querySelector("#optWhole").checked`);
  const did = { "Look for All File Types": kinds === "everything", "Try Smart Scan": mode === "smart", "Search the Whole Drive": whole }[words];
  t.ok(did, `“${words}” goes back to the choices with that chosen (${kinds}; ${mode})`);
  t.ok(await until(() => win.ask("!document.querySelector('#btnStart').disabled"), { why: "Start Scan" }), "And Start Scan can be pressed");
}

// ───────────────────────────────────────────────────────────── the files that get lost
const paint = path.join(TEMP, "photos");
fs.mkdirSync(paint, { recursive: true });
script("photos.ps1", { Folder: paint, Count: 18 });
const photo = (n) => fs.readFileSync(path.join(paint, `${n}.jpg`));
const WHEN = new Date("2026-05-17T10:20:30Z");

/** A camera's folder, a trip with foreign names, and files under a wrong name. */
function fill(drive, traps) {
  // The first thing on the drive is what the new file will be written over.
  drive.put("first.bin", made.noise(99, 1 << 20), WHEN);
  const names = ["IMG_0001.JPG", "IMG_0002.JPG", "IMG_0003.JPG", "IMG_0004.JPG", "Holiday photo 1.jpg", "Holiday photo 2 with a long name.jpg", "IMG_0007.JPG", "IMG_0008.JPG", "IMG_0009.JPG", "IMG_0010.JPG"];
  names.forEach((n, i) => drive.put(`DCIM\\100CANON\\${n}`, photo(i + 1), WHEN));
  drive.put("DCIM\\100CANON\\MVI_0011.MP4", made.mp4(5, 3_000_000), WHEN);
  drive.put("Trip\\Day 1\\letter.docx", made.docx("A made-up letter", 6), WHEN);
  drive.put("Trip\\Day 1\\Café menù.pdf", made.pdf("A made-up menu"), WHEN);
  drive.put("Trip\\Day 1\\Größe.txt", made.text("Größe", 60), WHEN);
  drive.put("Trip\\Day 1\\照片 1.jpg", photo(11), WHEN);
  drive.put("Trip\\Day 1\\sound.wav", made.wav(440), WHEN);
  if (traps) {
    drive.put("Trip\\Traps\\really a png.jpg", fs.readFileSync(path.join(paint, "one.png")), WHEN);
    drive.put("Trip\\Traps\\really a jpeg.png", photo(12), WHEN);
    drive.put("Trip\\Traps\\really text.mp4", made.text("Not a video", 300), WHEN);
    drive.put("Trip\\Traps\\really text.zip", made.text("Not an archive", 320), WHEN);
  }
  return drive.files();
}

/** Deep Scan must look for files at every sector, not at steps guessed from the first files. */
function everySector(t, dir) {
  const log = path.join(dir, ".recovme", "photorec.log");
  const steps = fs.existsSync(log) ? fs.readFileSync(log, "utf8").match(/^blocksize=\d+, offset=\d+/gm) || [] : [];
  t.ok(steps.length > 0 && steps.every((l) => l === "blocksize=512, offset=0"), `Deep Scan looked at every sector (${[...new Set(steps)].join("; ") || "no line about it"})`);
}

/** Everything a card must give back after a format: names, folders, dates and content. */
async function checkCard(t, s, dir, before, deleted) {
  t.ok(s.healthChecked > 0, `The files were checked for damage (${s.healthChecked})`);
  const { found, damaged } = await checkResults(t, s, dir);
  const inside = found.filter((f) => f.rel.startsWith("Original names\\"));
  const lost = before.filter((f) => f.name !== "first.bin" && !/Traps\\really text/.test(f.rel));
  const wrong = [];
  let whole = 0, dated = 0;
  for (const f of lost) {
    // The names of the top folders are gone; "DCIM" is told by what is in it.
    const under = f.rel.split("\\").slice(1).join("\\");
    const back = inside.find((x) => x.rel.endsWith(`\\${under}`) && (f.rel.startsWith("DCIM") ? /^Original names\\DCIM\\/ : /^Original names\\Lost folder \d+\\/).test(x.rel));
    if (!back) wrong.push(f.rel);
    else {
      if (back.sha === f.sha) whole++;
      if (Math.abs(back.when - f.when) <= 2000) dated++;
    }
  }
  t.ok(!wrong.length, wrong.length ? `Not back under their own name and folder: ${wrong.join("; ")}` : `All ${lost.length} files are back under their own name and folder`);
  t.ok(whole === lost.length, `${whole} of ${lost.length} are the same to the last byte`);
  t.ok(dated === lost.length, `${dated} of ${lost.length} kept their old date`);
  if (deleted) t.ok(inside.some((x) => x.name === deleted.name && x.sha === deleted.sha), `The photo deleted before the format is back too (${deleted.name})`);
  const seen = new Map();
  for (const f of found.filter((x) => x.size && !damaged.includes(x))) seen.set(f.sha, [...(seen.get(f.sha) || []), f.rel]);
  const twice = [...seen.values()].filter((x) => x.length > 1);
  t.ok(!twice.length, twice.length ? `There twice: ${twice.map((x) => x.join(" = ")).join("; ")}` : "No file is there twice");
  t.ok(!found.some((f) => /~\d/.test(f.name)), "No short names like LETTE~3.DOC");
  const good = new Set(lost.map((f) => f.sha));
  t.ok(!damaged.some((f) => good.has(f.sha)), "No whole file was called damaged");
  return { found, damaged };
}

// ═════════════════════════════════════════════════════════════ the rows
// Large enough that a scan can be stopped halfway: 16 GB were read in 6 seconds.
const CARD = new Drive("R", "CARD A", "exFAT", 65_536);
const STICK = new Drive("S", "STICK F", "FAT32", 2048, 64); // S: is its second partition
const EMPTY = new Drive("T", "EMPTY E", "exFAT", 512);
const DISK = new Drive("U", "DISK B", "NTFS", 2048);
console.log(`${os.version()}, ${os.release()}. Installed with ${process.env.INSTALL_ARGS}`);
try { ps("Set-DisplayResolution -Width 1920 -Height 1080 -Force"); } catch { /* then as it is */ }

await row("A0", true, "The update from the last public version", async (t) => {
  const old = spawnSync(path.resolve("installers", OLD_FILE), ["/S"], { timeout: 300_000 });
  t.ok(old.status === 0 && fs.existsSync(PROGRAM), "The old version is installed");
  const adb = path.join(PROGRAM, "resources", "engines", "adb");
  t.ok(fs.existsSync(path.join(adb, "adb.exe")), "The old version brought adb.exe along");
  await open();
  const mine = () => running("adb.exe").filter((p) => p.toLowerCase().startsWith(adb.toLowerCase()));
  await until(() => mine().length, { seconds: 60, every: 1000, why: "the old version's adb.exe" });
  await wait(4000);
  await picture("A0-old-version");
  t.ok(true, "Its adb.exe runs, as on a real computer");
  await close();
  t.note(mine().length ? "adb.exe goes on running after RecovMe is closed" : "adb.exe ended with RecovMe");
  const now = spawnSync(path.resolve("installers", NEW_FILE), process.env.INSTALL_ARGS.split(" "), { timeout: 300_000 });
  t.ok(now.status === 0, `The new version installs over it (${process.env.INSTALL_ARGS})`);
  await wait(3000);
  t.ok(!fs.existsSync(adb), "The adb folder is gone");
  t.ok(!mine().length, "That adb.exe no longer runs");
  t.ok(!walk(PROGRAM).some((f) => /adb/i.test(f.name)), "No adb file is left in the program folder");
  t.ok(ps(`(Get-Item '${exe()}').VersionInfo.ProductVersion`).startsWith(NEW_VERSION), `The program says ${NEW_VERSION}`);
  await open();
  t.ok(await until(() => win.ask("document.querySelectorAll('#drives .drv.vol').length > 0"), { seconds: 60, why: "the drives" }), "It opens and lists the drives");
  await close();
}, "the installer, then the app's window");

await row("Drives", true, "The virtual drives for this test", async (t) => {
  for (const d of [CARD, STICK, EMPTY, DISK]) {
    d.make();
    t.ok(fs.existsSync(d.root), `${d.label}: ${d.letter}:, ${d.fs}, ${d.mb} MB`);
  }
}, "set-up, no part of RecovMe");

await row("B1", true, "The start screen", async (t) => {
  await open();
  await until(() => win.ask("document.querySelectorAll('#drives .drv.vol').length >= 4 && !document.querySelector('.forming')"), { seconds: 60, why: "the drives" });
  await wait(2500);
  await picture("B1-start");
  await desktop("B1");
  t.ok((await win.text("#homeTitle")) === "Get Your Files Back", "The title is “Get Your Files Back”");
  t.ok(await win.ask("document.documentElement.dataset.look === 'dark'"), "It is dark");
  const list = await win.ask(`[...document.querySelectorAll("#drives .drv")].map((x) => x.innerText.replace(/\\s*\\n\\s*/g, " | "))`);
  t.note(`On the shelf: ${list.join(" / ")}`);
  for (const [d, size] of [[CARD, /68\.\d GB/], [STICK, /2\.1 GB/], [EMPTY, /53\d MB|53\d\.\d MB/], [DISK, /2\.1 GB/]]) {
    t.ok(list.some((x) => x.startsWith(`${d.label} (${d.letter}:)`) && size.test(x) && x.includes(d.fs)), `${d.label} is there with its name, size and format`);
  }
  t.ok(/Open a Disk Image/.test(list.at(-1)), "“Open a Disk Image…” is the last card");
  t.ok(!list.some((x) => /phone|ipad|android|backup/i.test(x)), "No phone and no backup is offered");
  t.ok(!(await win.text("#engineBadge")), "No part of RecovMe is missing");
  const bad = await win.misfits();
  t.ok(!bad.length, bad.length ? bad.join("; ") : "Nothing sticks out of the window");
  await win.click("#btnSettings");
  await until(() => win.shown("#settingsModal"), { why: "Settings" });
  await wait(700);
  t.ok((await win.text("#versionText")) === `Version ${NEW_VERSION}`, `Settings says “${await win.text("#versionText")}”`);
  await picture("B1-settings");
  await win.click("#settingsClose");
});

await row("B4", true, "A drive's page", async (t) => {
  await choose(CARD.label);
  await wait(1500);
  await picture("B4-card");
  t.ok((await win.text("#driveName")).startsWith(CARD.label), "The drive's name is the title");
  t.ok(/No app can know the percentage before a scan/.test(await win.text("#chanceBox") || ""), "It says that no app can know the percentage before a scan");
  t.note(`Its chance: ${await win.text("#driveChance")}. ${await win.text("#chanceReason")}`);
  t.ok(await until(() => win.ask("!document.querySelector('#btnStart').disabled"), { why: "Start Scan" }), "Start Scan can be pressed");
  const bad = await win.misfits();
  t.ok(!bad.length, bad.length ? bad.join("; ") : "Nothing sticks out or is cut off");
  await win.click("#moreBlock summary");
  await wait(600);
  await picture("B4-more-options");
  t.ok(await win.shown("#btnStart"), "Start Scan stays in reach with More Options open");
  // The computer's own drive: only looked at, never scanned.
  await win.click("#btnBack");
  await until(() => win.shown("#viewHome"), { why: "the start screen" });
  await win.ask(`(() => { const x = [...document.querySelectorAll("#drives .drv.vol")].find((x) => /\\(C:\\)|Drive C:/.test(x.innerText)); if (x) x.dataset.test = "own"; return !!x; })()`);
  await win.click('[data-test="own"]');
  await wait(1200);
  if (await win.shown("#modal")) {
    t.note(`Before its own drive RecovMe asks: ${await win.text("#modalText")}`);
    await picture("B4-own-drive-question");
    await win.click("#modalOk");
    await wait(1200);
  }
  await picture("B4-own-drive");
  t.note(`The computer's own drive: ${await win.text("#driveChance")}. ${await win.text("#chanceReason")}`);
  await win.click("#btnBack");
});

let cardBefore, cardResults;
await row("A1", true, "A memory card (exFAT) after a format, Smart Scan", async (t) => {
  cardBefore = fill(CARD, true);
  const deleted = cardBefore.find((f) => f.name === "IMG_0004.JPG");
  CARD.flush();
  fs.rmSync(path.join(CARD.root, deleted.rel));
  CARD.format();
  CARD.put("new note.txt", made.text("Written after the format", 40));
  CARD.flush();
  t.note(`${cardBefore.length} files were on the card; one was deleted, then the card was formatted`);

  const plain = path.join(HOME, "plain-program-test");
  fs.mkdirSync(plain);
  const canTry = await plainProgramCanWrite(plain);

  const dir = cardResults = await start({ label: CARD.label });
  t.ok(!othersMayWrite(dir).length, "During the scan only administrators may change the results folder");
  t.ok(!canRename(dir), "During the scan the results folder can't be renamed");
  // F5, Ctrl+R and the right mouse button must not lose the scan.
  await win.ask(`(() => { window.__menu = []; window.__keys = []; addEventListener("contextmenu", (e) => window.__menu.push(e.defaultPrevented)); addEventListener("keydown", (e) => window.__keys.push([e.key, e.ctrlKey, e.defaultPrevented])); return true; })()`);
  await win.key("F5", 116);
  await win.key("r", 82, { ctrl: true });
  await win.click("#scanTitle", { button: "right" });
  await wait(700);
  t.ok(await win.ask("window.__same === true"), "F5 and Ctrl+R don't load the window anew");
  const keys = await win.ask("window.__keys");
  t.ok(keys.some(([k, , held]) => k === "F5" && held), "RecovMe itself holds back F5");
  t.ok(keys.some(([k, ctrl, held]) => k === "r" && ctrl && held), "RecovMe itself holds back Ctrl+R");
  t.ok(await win.ask("window.__menu.length > 0 && window.__menu.every(Boolean)"), "The right mouse button opens no menu");
  await win.click("#btnStop");
  await until(() => win.shown("#modal"), { why: "the question about stopping" });
  t.ok((await win.text("#modalTitle")) === "Stop the Scan?", "Stop asks first");
  await picture("A1-stop-question");
  await win.click("#modalCancel");
  await wait(500);
  const on = await news();
  t.ok(!on.over && (await win.shown("#viewScan")), `After Cancel the scan goes on (${on.phase}, ${Math.round(on.percent ?? 0)}%)`);
  if (canTry) {
    const could = await plainProgramCanWrite(dir);
    const late = (await news()).over;
    late ? t.note("The scan ended before another program could try to write into the folder") : t.ok(!could, "During the scan another program can't write into the folder");
  } else t.note("Writing as a program without administrator rights could not be tried on this machine");
  await until(async () => { const n = await news(); return n.over || (n.phase === "deep" && n.percent > 25); }, { seconds: 300, why: "half of the scan" });
  await picture("A1-scanning");
  if ((await news()).over) t.note("The picture A1-scanning was taken after the scan was over: Deep Scan never said more than 25% before that");
  const s = await finished();
  const went = await phases();
  t.ok(["quick", "names", "deep"].every((p) => went.includes(p)), `Quick Scan, Old Folders and Deep Scan ran (${went.join(", ")})`);
  t.note(`It took ${s.elapsedSecs} s`);
  await deepProgress(t, "A1", dir);
  const { found, damaged } = await checkCard(t, s, dir, cardBefore, deleted);
  t.ok(!damaged.some((f) => /really a (png|jpeg)/.test(f.name)), "A PNG called .jpg and a JPEG called .png are not called damaged");
  const list = found.find((f) => f.rel === "Damaged files.txt") ? fs.readFileSync(path.join(dir, "Damaged files.txt"), "utf8") : "";
  for (const n of ["really text.mp4", "really text.zip"]) {
    const back = found.filter((f) => f.name === n);
    if (back.length) t.ok(back.every((f) => f.rel.startsWith(`${DAMAGED[1]}\\`)) && list.includes(n), `“${n}” is set aside as unreadable, with the reason in the list`);
    else t.note(`“${n}” did not come back`);
  }
  // Deep Scan knows both by what is in them, wherever on the card they begin.
  for (const n of ["really text.mp4", "really text.zip"]) {
    const was = cardBefore.find((f) => f.name === n);
    const as = found.filter((f) => f.sha === was.sha && /\.txt$/i.test(f.name) && !damaged.includes(f));
    t.ok(as.length > 0, `“${n}” is back as a text file too, the same to the last byte (${as.map((f) => f.rel).join("; ") || "no"})`);
  }
  t.note(`Outside “Original names”: ${found.filter((f) => !f.rel.startsWith("Original names\\")).map((f) => `${f.rel} (${f.size} bytes)`).join("; ")}`);
  t.ok(othersMayWrite(dir).some((l) => l.toLowerCase().includes(user)), "After the scan the folder belongs to the user again");
  t.ok(canRename(dir), "After the scan the folder can be renamed");
  if (found.some((f) => f.rel === "Recovery report.txt")) t.note("The report file is there");
});

await row("B6", true, "The results screen", async (t) => {
  t.ok(await win.shown("#viewDone"), "The results of the card are on the screen");
  // First in the window as it stands on this machine, then in the size RecovMe opens with.
  await wait(2200);
  await picture("B6-0-this-window");
  const cut = await win.misfits();
  t.ok(!cut.length, cut.length ? `In this window: ${cut.join("; ")}` : "In this window nothing sticks out or is cut off");
  await win.send("Emulation.setDeviceMetricsOverride", { width: 1120, height: 780, deviceScaleFactor: 1, mobile: false });
  const [tall, room] = await win.ask(`[document.querySelector("#viewDone").scrollHeight, document.querySelector("#viewDone").clientHeight]`);
  t.ok(tall <= room + 1, `The results fit on one screen (${tall} of ${room})`);
  t.ok(await win.shown("#btnCoffee") && await win.shown("#family"), "The coffee and the apps are beside them");
  const top = async (css, name) => {
    await win.ask(`document.querySelector(${JSON.stringify(css)}).scrollIntoView({ block: "center" })`);
    await wait(2200);
    await picture(name);
  };
  await top("#doneTitle", "B6-1-number");
  const bad = await win.misfits();
  t.ok(!bad.length, bad.length ? bad.join("; ") : "Nothing sticks out or is cut off");
  // A large window shows every file by name; the usual one has room for three.
  await win.send("Emulation.setDeviceMetricsOverride", { width: 1440, height: 1000, deviceScaleFactor: 1, mobile: false });
  await top("#donePhotos", "B6-2-files");
  const pictures = () => win.ask(`[document.querySelectorAll("#doneGrid .thumb").length, [...document.querySelectorAll("#doneGrid .thumb img")].filter((i) => i.complete && i.naturalWidth > 0).length]`);
  await until(async () => { const [all, drawn] = await pictures(); return all > 0 && all === drawn; }, { seconds: 10, why: "the photos" }).catch(() => {});
  const [all, drawn] = await pictures();
  t.ok(all > 0 && all === drawn, `${drawn} of ${all} photos are shown`);
  const finds = await win.ask(`[...document.querySelectorAll("#doneFiles .find")].map((x) => x.innerText.replace(/\\s*\\n\\s*/g, " | "))`);
  t.ok(["MVI_0011.MP4", "letter.docx", "sound.wav"].every((n) => finds.some((f) => f.startsWith(n))), `Other files are shown by name: ${finds.join(" / ")}`);
  // A press on a name opens its folder, never the file.
  await win.ask(`(() => { const x = [...document.querySelectorAll("#doneFiles .find")].find((x) => x.innerText.startsWith("letter.docx")); x.dataset.test = "letter"; return true; })()`);
  const programs = () => new Set(ps("Get-CimInstance Win32_Process | ForEach-Object { $_.Name }").split(/\r?\n/));
  const before = programs();
  await opensFolder(t, '[data-test="letter"]', (f) => f.endsWith("\\Day 1"), "A press on “letter.docx” opens its folder");
  await desktop("B6-folder");
  const more = [...programs()].filter((p) => !before.has(p));
  t.note(`Programs that started with it: ${more.join(", ") || "none"}`);
  await closeFolders();
  await opensFolder(t, "#btnOpen", (f) => f.toLowerCase() === cardResults.normalize("NFC").toLowerCase(), "“Open Recovered Files” opens the results folder");
  await closeFolders();
  // The damaged files are named once, under the bar, and the words open their folder.
  t.ok(await win.ask(`(() => { const x = [...document.querySelectorAll("#healthText .aside-link")].find((x) => /can't be opened$/.test(x.textContent)); if (x) x.dataset.test = "broken"; return !!x; })()`), "The line under the bar says how many can't be opened");
  await opensFolder(t, '[data-test="broken"]', (f) => f.endsWith("\\_Cannot be opened"), "A press on “… can't be opened” opens its folder");
  await closeFolders();
  await win.send("Emulation.setDeviceMetricsOverride", { width: 1120, height: 780, deviceScaleFactor: 1, mobile: false });
  await top("#coffeeNote", "B6-3-coffee");
  t.ok(await win.shown("#btnCoffee"), "“Buy Me a Coffee” is there");
  t.ok(await win.ask("document.querySelector('#coffeeNote img').naturalWidth > 0"), "With its code to scan");
  t.ok(/completely optional/.test(await win.text("#coffeeNote")), "And it says it is optional");
  await top("#family", "B6-4-apps");
  const apps = await win.ask(`[...document.querySelectorAll(".family-app b")].map((x) => x.textContent)`);
  t.ok(apps.length === 5 && (await win.ask(`[...document.querySelectorAll(".family-app img")].every((i) => i.naturalWidth > 0)`)), `Five apps stand on the trail: ${apps.join(", ")}`);
  await win.click("#btnDcegno");
  const link = () => ps(`Get-CimInstance Win32_Process | Where-Object { $_.Name -notmatch 'powershell|recovme' -and $_.CommandLine -match 'dcegno\\.com' } | ForEach-Object { $_.Name }`);
  try {
    t.ok(await until(link, { seconds: 30, every: 1500, why: "the browser" }), "The end of the trail opens dcegno.com in the browser");
  } catch {
    t.ok(false, "The end of the trail opens dcegno.com in the browser");
    await desktop("B6-link");
  }
  spawnSync(system("taskkill.exe"), ["/F", "/IM", "msedge.exe"]);
  await win.send("Page.bringToFront");
  await win.click("#btnMissing");
  await until(() => win.shown("#missModal"), { why: "the advice" });
  await top("#missTips", "B6-5-next");
  const advice = await win.ask(`[...document.querySelectorAll("#nextList li")].map((x) => x.textContent)`);
  t.ok((await win.text("#missTitle")) === "Still Missing Something?" && advice.length > 0, `It gives advice: ${advice.join(" / ")}`);
  t.ok(advice.some((a) => /Only photos, videos, music, documents and archives were looked for/.test(a)), "The advice fits this scan");
  await nextButton(t, "Look for All File Types");
  await win.send("Emulation.clearDeviceMetricsOverride");
  t.ok(!win.errors.length, win.errors.length ? `Errors in the window: ${win.errors.slice(0, 3).join(" | ")}` : "No errors in the window");
});

await row("A2", false, "A USB stick (FAT32) after a format, Smart Scan", async (t) => {
  const before = fill(STICK, false);
  STICK.format();
  STICK.put("new note.txt", made.text("Written after the format", 40));
  STICK.flush();
  const dir = await start({ label: STICK.label });
  const s = await finished();
  await checkCard(t, s, dir, before, null);
  await picture("A2-results");
});

await row("A3", true, "An empty card, All File Types, Deep Scan", async (t) => {
  const dir = await start({ label: EMPTY.label, kinds: ["everything"], mode: "deep" });
  const s = await finished();
  await picture("A3-nothing-found");
  const found = fs.existsSync(dir) ? walk(dir) : [];
  const bytes = found.reduce((n, f) => n + f.size, 0);
  everySector(t, dir);
  await deepProgress(t, "A3", dir);
  t.ok(s.total === 0, `${s.total} files are called recovered`);
  t.ok(bytes < 1 << 20, `The results folder holds ${bytes} bytes in ${found.length} files (${found.map((f) => f.rel).join("; ") || "nothing"})`);
  t.ok((await win.text("#doneWord")) === "No Files Found", `It says “${await win.text("#doneWord")}”`);
  t.ok((await win.text("#nextTitle")) === "What to Try Next" && (await win.ask("document.querySelectorAll('#nextList li').length > 0")), "It says what to try next");
  t.ok(!(await win.shown("#coffeeNote")) && !(await win.shown("#family")), "No coffee and no apps after a scan that found nothing");
  await nextButton(t);
});

await row("A9", true, "A whole drive with two partitions, All File Types, Deep Scan", async (t) => {
  const put = [15, 16, 17].map((n) => ({ rel: `Whole\\In the second partition ${n}.jpg`, sha: sha(photo(n)), data: photo(n) }));
  put.forEach((f) => STICK.put(f.rel, f.data, WHEN));
  STICK.flush();
  put.forEach((f) => fs.rmSync(path.join(STICK.root, f.rel)));
  STICK.flush();
  const dir = await start({ label: STICK.label, whole: true, kinds: ["everything"], mode: "deep" });
  t.ok(!path.basename(dir).includes(STICK.label), `It scans the whole drive, not the volume (${path.basename(dir)})`);
  const s = await finished();
  await picture("A9-whole-drive");
  const { found } = await checkResults(t, s, dir);
  const back = put.filter((f) => found.some((x) => x.sha === f.sha));
  everySector(t, dir);
  t.ok(back.length === 3, `${back.length} of 3 photos deleted from its second partition are back, the same to the last byte`);
});

await row("A4", false, "Photos deleted from a card, Quick Scan", async (t) => {
  for (let i = 1; i <= 5; i++) EMPTY.put(`Party\\Photo number ${i}.jpg`, photo(i), WHEN);
  const before = EMPTY.files();
  EMPTY.flush();
  before.forEach((f) => fs.rmSync(path.join(EMPTY.root, f.rel)));
  EMPTY.flush();
  const dir = await start({ label: EMPTY.label, kinds: ["photos"], mode: "quick" });
  await finished();
  const found = walk(dir);
  const back = before.filter((f) => found.some((x) => x.name === f.name && x.sha === f.sha));
  t.ok(back.length === 5, `${back.length} of 5 photos are back with their names, the same to the last byte`);
  await picture("A4-results");
  await nextButton(t, "Try Smart Scan");
});

await row("A5", true, "Stop halfway through a Deep Scan", async (t) => {
  const dir = await start({ label: CARD.label, mode: "deep" });
  const watch = follow(dir);
  t.ok(running("photorec_win.exe").length > 0, "The search engine runs");
  const at = await until(searched(35), { seconds: 300, every: 60, why: "a third of the scan" }).finally(() => watch.stop());
  t.ok(!at.over && at.phase === "deep", at.over ? "Deep Scan ended before it said that a third was read" : `Stopped at ${Math.round(at.percent)}% of Deep Scan`);
  // Written down in every case, also when Stop can't be pressed any more.
  let s, took;
  try {
    await win.click("#btnStop");
    await until(() => win.shown("#modal"), { why: "the question about stopping" });
    await win.click("#modalOk");
    const began = Date.now();
    s = await finished(120);
    took = (Date.now() - began) / 1000 - 1.5;
    await picture("A5-stopped");
  } finally {
    await watch.end(t);
    await deepProgress(t, "A5", dir, watch.zero);
  }
  t.ok(took < 20, `It stopped after ${took.toFixed(1)} s`);
  t.ok(s.stopped && /Stopped early/.test(await win.text("#doneEyebrow")), "The end says the scan was stopped");
  t.ok(s.total > 0 && walk(dir).length > 0, `What was found until then is there (${s.total} files)`);
  t.ok(!running("photorec_win.exe").length, "The search engine no longer runs");
  t.ok(othersMayWrite(dir).some((l) => l.toLowerCase().includes(user)) && canRename(dir), "The results folder is free again");
});

await row("A6", true, "Windows' saved copies (NTFS)", async (t) => {
  const names = ["Photos\\Garden 1.jpg", "Photos\\Garden 2.jpg", "Photos\\Garden 3.jpg", "Photos\\Garden 4.jpg", "Papers\\Größe und Preis.docx", "Papers\\Menù.pdf"];
  names.slice(0, 4).forEach((n, i) => DISK.put(n, photo(i + 5), WHEN));
  DISK.put(names[4], made.docx("A made-up offer", 8), WHEN);
  DISK.put(names[5], made.pdf("Another made-up menu"), WHEN);
  const before = DISK.files();
  DISK.savedCopy();
  const gone = [names[0], names[4]], kept = [names[1], names[3], names[5]];
  gone.forEach((n) => fs.rmSync(path.join(DISK.root, n)));
  fs.renameSync(path.join(DISK.root, names[2]), path.join(DISK.root, "Photos\\Now with another name.jpg"));
  DISK.flush();
  const copies = DISK.savedList();
  t.ok(copies.split(/\r?\n/).filter(Boolean).length > 0, "Windows made a saved copy of this drive");
  await choose(DISK.label);
  await until(() => win.shown("#savedBlock"), { seconds: 40, why: "Windows' saved copies on the drive's page" });
  t.ok(await win.ask("document.querySelector('#optSaved').checked"), "“Look in Windows' saved copies first” is on");
  t.note(await win.text("#savedText"));
  await picture("A6-choices");
  // start() goes back to the list and comes in again, as a person might.
  const dir = await start({ label: DISK.label, first: "#savedBlock" });
  const s = await finished();
  await picture("A6-results");
  noProblem(t, s);
  t.note(`The steps that were seen: ${(await phases()).join(", ")}`);
  const back = walk(path.join(dir, "From Windows saved copies"));
  const wanted = before.filter((f) => gone.includes(f.rel));
  t.ok(wanted.length === 2 && wanted.every((f) => back.some((x) => x.rel === f.rel && x.sha === f.sha)), `The deleted files are whole, with names and folders (${back.map((f) => f.rel).join("; ")})`);
  t.ok(!back.some((x) => kept.includes(x.rel) || x.rel === names[2]), "Files that are still there, or only have a new name, are not copied");
  const note = (s.notes || []).find((n) => /Windows had kept/.test(n)) || "";
  const said = +(note.match(/(\d+) deleted files? came back/) || [])[1];
  t.ok(said === 2 && back.length === 2, `The saved copies were searched: the end says ${said} files came from them, and the folder holds ${back.length}`);
  t.ok(/\d{4}-\d\d-\d\d \d\d:\d\d/.test(note), `The end names the saved copy and its date: ${note}`);
  t.ok(DISK.savedList() === copies, "RecovMe made, changed and deleted no saved copy");
});

await row("A7", false, "The window's X during a scan", async (t) => {
  const dir = await start({ label: CARD.label, mode: "deep" });
  const at = await until(searched(15), { seconds: 300, every: 60, why: "the scan" });
  t.ok(!at.over && at.phase === "deep" && !(await news()).over, "The scan is running");
  t.ok(await close(90), "RecovMe closes by itself");
  t.ok(!running("photorec_win.exe").length, "The search engine no longer runs");
  t.ok(othersMayWrite(dir).some((l) => l.toLowerCase().includes(user)), "The results folder is free again");
  await open();
  await wait(5000);
  t.ok(!(await win.shown("#modal")), "The next start says nothing about it");
});

await row("A8", false, "RecovMe ended by force during a scan", async (t) => {
  await start({ label: CARD.label, mode: "deep" });
  const at = await until(searched(15), { seconds: 300, every: 60, why: "the scan" });
  t.ok(!at.over && at.phase === "deep" && !(await news()).over, "The scan is running");
  win.close();
  spawnSync(system("taskkill.exe"), ["/F", "/IM", "recovme.exe"]);
  await wait(3000);
  t.note(running("photorec_win.exe").length ? "The search engine went on after RecovMe was ended" : "The search engine ended with RecovMe");
  spawnSync(system("taskkill.exe"), ["/F", "/IM", "photorec_win.exe"]);
  await open();
  await until(() => win.shown("#modal"), { seconds: 20, why: "the message about the last scan" });
  t.ok((await win.text("#modalTitle")) === "The Last Scan Didn't Finish", "The next start says the last scan didn't finish");
  await picture("A8-unfinished");
  await win.click("#modalOk");
  await close();
  await open();
  await wait(5000);
  t.ok(!(await win.shown("#modal")), "And not at the start after that");
});

await close();

// ───────────────────────────────────────────────────────────── the end
const failed = rows.filter((r) => !r.pass);
const line = (r) => `| ${r.id} | ${r.must ? "must" : "extra"} | ${r.pass ? "PASS" : "**FAIL**"} | ${r.title} | ${r.how} | ${r.checks.filter((c) => c.good).length} of ${r.checks.length} | ${r.seconds} s |`;
const cell = (s) => s.replace(/\s+/g, " ").replace(/[<>|]/g, " ");
const report = [
  `# RecovMe ${NEW_VERSION} on ${os.version()} (${os.release()})`, "",
  `Installed over ${process.env.OLD_TAG} with \`${process.env.INSTALL_ARGS}\`. Used through its own window. Virtual drives and made-up files; no real card or USB stick.`, "",
  "| Row | | Result | What | How | Checks | Time |", "|---|---|---|---|---|---|---|", ...rows.map(line), "",
  ...rows.flatMap((r) => [`## ${r.id}: ${r.title}`, "", ...r.checks.map((c) => `- ${c.good ? "ok" : "**FAIL**"}: ${cell(c.words)}`), ...r.notes.map((n) => `- note: ${cell(n)}`), ""]),
].join("\n");
fs.writeFileSync(path.join(REPORT, "report.md"), report);
if (process.env.GITHUB_STEP_SUMMARY) fs.appendFileSync(process.env.GITHUB_STEP_SUMMARY, report);
console.log(`\n${rows.length - failed.length} of ${rows.length} rows pass${failed.length ? `; not: ${failed.map((r) => r.id).join(", ")}` : ""}`);
process.exit(failed.length ? 1 : 0);
