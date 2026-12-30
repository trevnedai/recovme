// RecovMe — Copyright © 2026 Dhan Denvert Asuncion
// SPDX-License-Identifier: GPL-3.0-or-later (with additional terms: see NOTICE.md)
// Sample data for looking at the interface without a drive or the Rust core. It is used only
// when the page is open outside the app, for example:
//   index.html?demo=setup   ?demo=scan   ?demo=done   ?demo=empty   &os=windows   &update
(() => {
  "use strict";
  const has = (name) => new RegExp(`[?&]${name}\\b`).test(location.search);
  const windows = /[?&]os=windows\b/.test(location.search);
  const home = windows ? "C:\\Users\\you" : "/Users/you";
  const wait = (ms) => new Promise((r) => setTimeout(r, ms));

  // Small painted scenes: sky, sun, far hills, near hills, and what is special about each.
  const SCENES = [
    ["#9cc9e8", "#f6c453", "#3f7f6b", "#2b5d50", "water"], ["#f4a77a", "#ffe08a", "#7a4f6d", "#4a3550", "birds"],
    ["#bfe3f2", "#fff3b0", "#5a9a6e", "#3d7a55", "tree"], ["#1d2f4f", "#f4f0dc", "#2c4a6b", "#16263f", "stars"],
    ["#fbd3a5", "#ff9a5a", "#c76b4a", "#8e4a3a", "birds"], ["#a7d8de", "#fff7c2", "#e9d39a", "#2f8fa0", "boat"],
    ["#cdd9e6", "#f2f2f2", "#8a9aab", "#5e6e80", "snow"], ["#ffcfa8", "#ff7f50", "#3b5b7a", "#24405a", "city"],
  ];
  const EXTRA = {
    water: "<path d='M0 78h100v22H0z' fill='#5fa3c4'/><path d='M12 86h24M50 91h30M30 96h20' stroke='#fff' stroke-opacity='.5'/>",
    birds: "<path d='m24 26 4 3 4-3m6 7 3 2 3-2' fill='none' stroke='#3a2a3a' stroke-width='1.4'/>",
    tree: "<path d='M70 84V62' stroke='#6b4a2f' stroke-width='3'/><circle cx='70' cy='54' r='12' fill='#2f6b46'/>",
    stars: "<g fill='#fff'><circle cx='14' cy='16' r='.9'/><circle cx='32' cy='9' r='.7'/><circle cx='46' cy='22' r='.8'/><circle cx='84' cy='12' r='.9'/><circle cx='22' cy='34' r='.6'/></g>",
    boat: "<path d='M28 76h26l-5 8H33z' fill='#fff'/><path d='M41 74V52l13 20z' fill='#f07f5a'/>",
    snow: "<path d='m22 48-7 8 6-1 5 4 5-5 5 3z' fill='#fff'/><path d='m62 38-8 9 6-1 5 4 5-4 6 4z' fill='#fff'/>",
    city: "<g fill='#1b2f44'><path d='M10 90V56h13v34M27 90V46h11v44M43 90V62h14v28M62 90V50h10v40M77 90V60h14v30'/></g><g fill='#ffd98a'><path d='M13 60h3v3h-3zM30 52h3v3h-3zM47 68h3v3h-3zM65 56h3v3h-3zM80 66h3v3h-3zM30 64h3v3h-3z'/></g>",
  };
  function photo(n) {
    const [sky, sun, far, near, extra] = SCENES[n % SCENES.length];
    const x = 34 + ((n * 13) % 40), s = (n * 7) % 12;
    const svg = `<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 100 100' width='1200' height='1200'><rect width='100' height='100' fill='${sky}'/><circle cx='${x + 14}' cy='28' r='10' fill='${sun}'/><path d='M0 ${70 - s}L22 ${48 + s}L40 64L62 ${38 + s / 2}L100 70V100H0Z' fill='${far}'/><path d='M0 86L30 ${70 + s / 2}L55 82L80 68L100 80V100H0Z' fill='${near}'/>${EXTRA[extra]}</svg>`;
    return "data:image/svg+xml," + encodeURIComponent(svg);
  }

  const mounts = (mac, win) => [windows ? win : mac];
  const card = {
    level: "good", headline: "Good Chance", reason: "Memory cards and USB sticks keep deleted files until something new is saved over them.",
    tips: ["Don't take new photos or copy anything onto it until you have your files back.", "After a format, files come back without their names. Keep “Search the whole drive” turned on."],
  };
  const DRIVES = [
    { disk: { id: "disk4", label: "SanDisk Extreme SD", detail: "64.0 GB · Card", size: 64e9, device: "/dev/rdisk4", kind: "removable", isWholeDisk: true, quickSupported: false, mountPoints: mounts("/Volumes/CAMERA", "E:\\"), chance: card },
      volumes: [{ id: "disk4s1", label: "CAMERA", detail: "64.0 GB · ExFAT", size: 64e9, device: "/dev/rdisk4s1", kind: "removable", filesystem: "exfat", quickSupported: true, mountPoints: mounts("/Volumes/CAMERA", "E:\\"), chance: card }] },
    { disk: { id: "disk6", label: "WD My Passport", detail: "2.0 TB · External", size: 2e12, device: "/dev/rdisk6", kind: "external", isWholeDisk: true, quickSupported: false, mountPoints: mounts("/Volumes/Backup", "D:\\") },
      volumes: [{ id: "disk6s2", label: "Backup", detail: "2.0 TB · NTFS", size: 2e12, device: "/dev/rdisk6s2", kind: "external", filesystem: "ntfs", quickSupported: true, mountPoints: mounts("/Volumes/Backup", "D:\\"),
        chance: { level: "fair", headline: "Fair Chance", reason: "An external hard drive keeps deleted files until something new is saved over them.", tips: ["Stop saving anything onto it."] } }] },
    { disk: { id: "disk0", label: windows ? "Samsung SSD" : "Apple SSD", detail: "1.0 TB · Internal", size: 1e12, device: "/dev/rdisk0", kind: "internal", isWholeDisk: true, isSystem: true, quickSupported: false, mountPoints: mounts("/", "C:\\"),
        warning: windows ? "Internal SSD: it erases deleted files by itself, so little can be found. Check the Recycle Bin, File History or OneDrive first." : "Mac internal drive: it is encrypted and uses TRIM, so deleted files can't be carved back. Check Trash, Time Machine or iCloud instead." },
      volumes: [] },
  ];

  window.RecovDemo = {
    version: "0.4.0",
    handler: null,
    fast: false,
    empty: false,
    listen(h) { this.handler = h; },

    /** Goes to the screen that was asked for in the address. */
    async autoplay(app) {
      const m = /[?&]demo=(\w+)/.exec(location.search);
      const step = m ? m[1] : window.__RECOVME_DEMO__ || "";
      if (!["setup", "scan", "done", "empty"].includes(step)) return;
      this.fast = step === "done" || step === "empty";
      this.empty = step === "empty";
      await app.pick("disk4s1");
      if (this.empty) app.mode("quick");
      if (step === "setup") return;
      await wait(150);
      app.start();
    },

    async call(cmd, args) {
      switch (cmd) {
        case "platform": return windows ? "windows" : "macos";
        case "engine_status": return { photorec: "/x/photorec", tskRecover: "/x/tsk_recover" };
        case "default_output_dir": return home;
        case "pick_folder": return windows ? "D:\\Recovered" : "/Volumes/Backup/Recovered";
        case "pick_image": return { id: "image", label: "old-card.img", detail: "32.0 GB · Disk image", size: 32e9, device: "/x/old-card.img", kind: "image", isWholeDisk: true, quickSupported: true, mountPoints: [] };
        case "check_update": await wait(500); return has("update") ? { version: "0.4.1", current: "0.4.0" } : null;
        case "install_update": return new Promise(() => {});
        case "list_phones": return [];
        case "list_drives": await wait(120); return DRIVES;
        case "list_saved_copies": return windows ? [{ made: "20 December 2026" }, { made: "13 December 2026" }] : [];
        case "legal_texts": return { notice: "RecovMe\nCopyright © 2026 Dhan Denvert Asuncion\n\n(The notices appear here in the app.)", license: "GNU GENERAL PUBLIC LICENSE\nVersion 3, 29 June 2007\n\n(The full text appears here in the app.)" };
        case "stop_scan": this.stopped = true; return null;
        case "start_scan":
          this.run(args.opts);
          return `${home}/Recovered - CAMERA`;
      }
      return null; // check_output, open_path, open_url, open_time_machine
    },

    async run(opts) {
      this.stopped = false;
      const phone = /^(adb|iosbackup):/.test(opts.device);
      const { fast, empty } = this;
      const beat = () => wait(fast ? 60 : 700);
      const send = (o) => this.handler({ type: "progress", percent: null, etaSecs: null, pass: null, detail: "", filesFound: files, ...o });
      const found = (n) => this.handler({ type: "files", files: Array.from({ length: n }, () => ({ path: photo(shown), name: `IMG_${2041 + shown++}.JPG`, category: "photos", size: 1 })) });
      let files = 0, shown = 0;
      await beat();
      if (phone) {
        for (let p = 0; p <= 100 && !this.stopped; p += fast ? 25 : 5) {
          files += 6;
          send({ phase: "copy", label: "Copying files", percent: p, etaSecs: (100 - p) * 2, detail: `${files} files copied` });
          if (p % 10 === 0) found(1);
          await beat();
        }
      } else {
        if (opts.mode !== "deep")
          for (let i = 0; i < 4 && !this.stopped; i++) {
            files += empty ? 0 : 14;
            send({ phase: "quick", label: "Quick Scan — finding deleted files with their names", detail: "Reading the drive's file table" });
            await beat();
          }
        if (opts.mode !== "quick")
          for (let p = 0; p <= 100 && !this.stopped; p += fast ? 20 : 1.3) {
            // Files lie together, as on a real drive: many in some places, none in others.
            const here = Math.sin(p * 0.35) + Math.sin(p * 0.13 + 1) > 0.5 ? 5 + Math.round((p * 7) % 11) : 0;
            files += here;
            send({ phase: "deep", label: "Deep Scan — searching every block for lost files", percent: p, pass: 1, etaSecs: Math.max(0, (100 - p) * 21), detail: `Pass 1 · ${(p * 0.64).toFixed(1)} GB of 64.0 GB read` });
            if (here) found(here > 9 ? 2 : 1);
            await beat();
          }
      }
      send({ phase: "organize", label: "Organizing your files", percent: 60, detail: "Sorting by type, naming photos by date, removing duplicates" });
      await wait(fast ? 100 : 1600);
      const done = { type: "done", sessionDir: `${home}/Recovered - CAMERA`, stopped: this.stopped, elapsedSecs: 1312, notes: [], samplePhotos: [], total: 0, totalBytes: 0, categories: [] };
      this.handler(empty ? { ...done, elapsedSecs: 74 } : {
        ...done, total: 412, totalBytes: 2.9e9, originalNames: 58, originalNamesPath: "/x/Original names", duplicatesRemoved: 61, smallSetAside: 133, healthChecked: 322,
        partlyDamaged: 9, partlyDamagedPath: "/x/_Partly damaged", cantOpen: 4, cantOpenPath: "/x/_Cannot be opened",
        categories: [
          { key: "photos", label: "Photos", count: 287, bytes: 1.9e9, path: "/x/Photos" },
          { key: "videos", label: "Videos", count: 21, bytes: 8.1e8, path: "/x/Videos" },
          { key: "documents", label: "Documents", count: 33, bytes: 1.2e8, path: "/x/Documents" },
        ],
        samplePhotos: Array.from({ length: 16 }, (_, i) => photo(i)),
        sampleFiles: [
          ["videos", "Birthday party.mp4", 1.84e8], ["videos", "First steps.mov", 9.6e7], ["audio", "Voice memo 12.m4a", 4.1e6],
          ["audio", "Our song.mp3", 7.9e6], ["documents", "Wedding speech.docx", 4.2e4], ["documents", "House contract.pdf", 2.3e6],
        ].map(([category, name, size]) => ({ category, name, size, path: `/x/${name}` })),
      });
    },
  };
})();
