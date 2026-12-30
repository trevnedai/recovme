// RecovMe — Copyright © 2026 Dhan Denvert Asuncion
// SPDX-License-Identifier: GPL-3.0-or-later (with additional terms: see NOTICE.md)
// RecovMe front end. Talks to the Rust core through Tauri commands and events.
// Opened outside Tauri (or with ?demo), it runs on the sample data of demo.js.
(() => {
  "use strict";
  const T = window.__TAURI__;
  const DEMO = !T || /[?&]demo\b/.test(location.search) || !!window.__RECOVME_DEMO__;
  const Demo = window.RecovDemo;
  const ICON = window.RecovIcons;
  const { Shapes } = window.RecovDots;
  const $ = (id) => document.getElementById(id);
  const root = document.documentElement;

  const state = {
    groups: [],
    phones: [], // phones and backups are switched off in devices.rs: always empty
    selected: null, // Drive
    places: new Set(["trash", "thumbnails", "apps"]),
    categories: new Set(["photos", "videos", "documents"]),
    mode: "smart",
    output: null,
    platform: "macos",
    view: "",
    scanning: false,
    startedAt: 0,
    sessionDir: null,
    savedCopies: [], // Windows' saved copies of the chosen drive
    run: null, // the options of the scan that is running
    lastPhase: null,
  };

  // ───────────────────────────────────────────────────────────── helpers
  const fmtBytes = (b) => {
    const u = ["B", "KB", "MB", "GB", "TB"];
    let i = 0;
    b = Number(b || 0);
    while (b >= 1000 && i < u.length - 1) { b /= 1000; i++; }
    return i === 0 ? `${b} B` : `${b >= 100 ? b.toFixed(0) : b.toFixed(1)} ${u[i]}`;
  };
  const fmtNum = (n) => Number(n || 0).toLocaleString();
  const fmtDur = (s) => {
    s = Math.max(0, Math.round(s));
    const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), x = s % 60;
    return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${String(x).padStart(2, "0")}` : `${m}:${String(x).padStart(2, "0")}`;
  };
  const fmtEta = (s) => {
    if (s == null) return "—";
    if (s < 60) return "< 1 min";
    if (s < 3600) return `${Math.round(s / 60)} min`;
    return `${Math.floor(s / 3600)} h ${Math.round((s % 3600) / 60)} min`;
  };
  /** The time of day a scan should end. The day too, when that is not today. */
  const fmtEnd = (s) => {
    if (s == null || s < 60) return "";
    const end = new Date(Date.now() + s * 1000);
    const time = end.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
    return end.toDateString() === new Date().toDateString() ? `Around ${time}` : `Around ${time}, ${end.toLocaleDateString([], { weekday: "long" })}`;
  };
  const count = (n, one, many) => `${fmtNum(n)} ${n === 1 ? one : many}`;
  const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
  const imgSrc = (p) => (DEMO ? p : T.core.convertFileSrc(p));
  const cutAt = (p) => Math.max(p.lastIndexOf("/"), p.lastIndexOf("\\"));
  const nameOf = (p) => (p.startsWith("data:") ? "Sample photo" : p.slice(cutAt(p) + 1));
  const wait = (ms) => new Promise((r) => setTimeout(r, ms));
  /** Writes only what is new: screen readers hear a change once. */
  const say = (el, text) => {
    if (el.textContent !== text) el.textContent = text;
  };

  // What RecovMe remembers, on this computer only.
  const store = {
    get(key, otherwise) {
      try {
        const v = localStorage.getItem(`recovme.${key}`);
        return v === null ? otherwise : JSON.parse(v);
      } catch (_) {
        return otherwise;
      }
    },
    set(key, value) {
      try { localStorage.setItem(`recovme.${key}`, JSON.stringify(value)); } catch (_) {}
    },
  };

  let toastTimer;
  function toast(msg) {
    const t = $("toast");
    t.textContent = msg;
    t.classList.remove("hidden");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => t.classList.add("hidden"), 4500);
  }

  // One dialog at a time: the rest of the window is made inert, Tab stays inside,
  // Escape closes, and focus returns to where it was.
  let closeOpenModal = null;
  const TABBABLE = "button, input, summary, pre[tabindex]";
  function openModal(el, onClose, focusEl) {
    if (closeOpenModal) closeOpenModal();
    const back = document.activeElement;
    const app = document.querySelector(".app");
    app.inert = true;
    el.classList.remove("hidden");
    const onKey = (e) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        close();
      } else if (e.key === "Tab") {
        const items = [...el.querySelectorAll(TABBABLE)].filter((x) => !x.disabled && x.tabIndex >= 0 && x.getClientRects().length);
        if (!items.length) return;
        const i = items.indexOf(document.activeElement);
        const next = e.shiftKey ? (i <= 0 ? items.length - 1 : i - 1) : (i === items.length - 1 ? 0 : i + 1);
        e.preventDefault();
        items[next].focus();
      }
    };
    function close(result) {
      if (closeOpenModal !== close) return;
      closeOpenModal = null;
      el.classList.add("hidden");
      app.inert = false;
      document.removeEventListener("keydown", onKey, true);
      if (back && back.focus) back.focus({ preventScroll: true });
      onClose(result);
    }
    document.addEventListener("keydown", onKey, true);
    closeOpenModal = close;
    (focusEl || el.querySelector("button")).focus();
    return close;
  }
  /** A dialog that only tells something: its button, Escape or a click beside it closes it. */
  function openSheet(el, closeButton, focusEl) {
    const close = openModal(el, () => {}, focusEl || closeButton);
    closeButton.onclick = () => close();
    el.onclick = (e) => {
      if (e.target === el) close();
    };
    return close;
  }

  function dialog(title, text, okLabel = "Continue", alertOnly = false, focusCancel = false) {
    return new Promise((resolve) => {
      $("modalCancel").classList.toggle("hidden", alertOnly);
      $("modalTitle").textContent = title;
      $("modalText").textContent = text;
      $("modalOk").textContent = okLabel;
      const close = openModal($("modal"), (v) => resolve(v === true), focusCancel ? $("modalCancel") : $("modalOk"));
      $("modalOk").onclick = () => close(true);
      $("modalCancel").onclick = () => close(false);
    });
  }

  async function call(cmd, args) {
    if (DEMO) return Demo.call(cmd, args);
    return T.core.invoke(cmd, args);
  }
  const openUrl = (url) => call("open_url", { url }).catch((e) => toast(`Couldn't open the browser: ${e}`));
  async function openPath(p) {
    try {
      await call("open_path", { path: p });
    } catch (e) {
      toast(`Couldn't open the folder: ${e}`);
    }
  }
  /** Something small asked of the window itself. Nothing depends on it. */
  function askWindow(what) {
    if (DEMO) return;
    try {
      Promise.resolve(what(T.window.getCurrentWindow())).catch(() => {});
    } catch (_) {}
  }

  // ───────────────────────────────────────────────────────────── the look
  const rgb = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16) / 255);
  const colours = (o) => Object.fromEntries(Object.entries(o).map(([k, v]) => [k, typeof v === "string" ? rgb(v) : v]));
  const PALETTE = {
    dark: colours({
      dark: true, strength: 0.4, rest: "#2c665b", bright: "#fffaeb", teal: "#3cc4ab", tealDim: "#1b6558", cream: "#f3efe2",
      coral: "#f07f5a", amber: "#f9a62b", quiet: "#25554c",
      photos: "#f07f5a", videos: "#f9a62b", audio: "#ffd98a", documents: "#f6ecd2", archives: "#7fe0cf",
    }),
    light: colours({
      dark: false, strength: 0.62, rest: "#a9c2bb", bright: "#0b3b33", teal: "#0b7a6b", tealDim: "#7db5aa", cream: "#0f1d1a",
      coral: "#e0673f", amber: "#ef9410", quiet: "#b7cbc5",
      photos: "#d4572f", videos: "#ea9310", audio: "#8f7212", documents: "#6e5b33", archives: "#159c88",
    }),
  };
  const lightSystem = window.matchMedia("(prefers-color-scheme: light)");
  const lessMotion = window.matchMedia("(prefers-reduced-motion: reduce)");
  let look = store.get("look", "dark");
  const lookNow = () => (look === "match" ? (lightSystem.matches ? "light" : "dark") : look === "light" ? "light" : "dark");
  let dots = null;

  function applyLook() {
    root.dataset.look = lookNow();
    askWindow((w) => w.setTheme(look === "match" ? null : lookNow()));
    if (dots) dots.repaint();
    DriveMap.draw();
  }
  function applyMotion() {
    const still = lessMotion.matches || store.get("motion", true) === false;
    root.classList.toggle("calm", still);
    if (dots) dots.setCalm(still);
  }

  /**
   * What this computer kept up with in its first seconds, so the next start is smooth at once.
   * Forgotten after a week: it may only have been busy.
   */
  function rememberPace() {
    const now = Date.now(), was = store.get("pace", {});
    if (was.at && now - was.at > 7 * 864e5) store.set("pace", {});
    setTimeout(() => {
      if (dots && !state.scanning && dots.level() > (was.level || 0)) store.set("pace", { level: dots.level(), at: now });
    }, 5000);
  }

  /** The dots become `els`, then the real things stand there. */
  function formUp(els, ms) {
    if (!dots) return els.forEach((el) => el.classList.remove("forming"));
    els.forEach((el) => el.classList.add("forming"));
    dots.form(els, ms, () => els.forEach((el) => el.classList.remove("forming")));
  }

  // The large picture of each screen, made of dots.
  const appIcon = new Image();
  const stage = {
    home(kind) {
      if (kind) dots.show("hero", $("stageHome"), (w, h, P) => Shapes.device(kind, w * 0.9, h * 0.94, new Set(["everything"]), P), { tilt: true, quick: true });
      else if (appIcon.complete && appIcon.naturalWidth) dots.show("hero", $("stageHome"), (w, h, P) => Shapes.picture(appIcon, Math.min(w, h), 1500, P), { tilt: true, quick: state.view === "home" && !launching });
    },
    setup() {
      const d = state.selected;
      if (d) dots.show("hero", $("stageSetup"), (w, h, P) => Shapes.device(artKind(d), Math.min(w * 0.84, 330), h * 0.92, state.categories, P), { tilt: true, keep: true });
    },
    scan() {
      const { percent } = scanNow;
      dots.show("hero", $("stageScan"), (w, h, P) => Shapes.arrow(Math.min(w, h), percent == null ? null : percent / 100, P), { tilt: true, keep: true });
    },
    // Numbers are written in the app's own font, so they read at a glance.
    done() {
      dots.drop("hero");
    },
  };
  function drawStage(kind) {
    if (!dots || !stage[state.view]) return;
    dots.setWorking(state.view === "scan");
    stage[state.view](kind);
  }

  const KIND_LABEL = { removable: "Card or USB stick", external: "External drive", internal: "Internal drive", image: "Disk image", android: "Android phone", "ios-backup": "iPhone or iPad backup" };
  // What phone recovery can and can't do, said plainly. Shown before the first
  // phone scan and on the setup screen, so nobody starts with false hopes.
  const EXPECT = {
    android: {
      lead: "RecovMe can't search a phone block by block like a memory card. It can only copy files that still exist on the phone. Most fully deleted files are gone for good, and no app can bring them back.",
      can: [
        "Photos and videos deleted in about the last 30 days, while they are still in the phone's trash",
        "Files in the trash of Samsung, Xiaomi, Huawei, OPPO, vivo and other gallery and file apps",
        "Photos and videos you viewed in Telegram, and media WhatsApp and other chat apps still keep on the phone",
        "Photos and downloads that were never finished saving",
        "Small, low-quality previews (thumbnails) of some deleted photos, mostly on phones older than Android 10",
      ],
      cant: [
        "Files removed from the trash, or deleted more than about 30 days ago",
        "Anything after the phone was reset to factory settings",
        "Text messages, contacts and call history",
        "Photos that are only in the cloud (Google Photos, OneDrive…)",
      ],
      why: "<b>Why:</b> Android phones encrypt their storage, and the phone wipes the space of deleted files by itself. Once that happens, the data no longer exists anywhere on the phone.",
      first: "<b>Check these first:</b> the Trash in your Gallery or Google Photos app, and photos.google.com → Trash (kept 60 days). If the phone has a memory card, take it out and scan it in a card reader: that is where recovery works best.",
    },
    "ios-backup": {
      lead: "Apple doesn't let any app read an iPhone's storage directly, not even to look for deleted files. RecovMe can only read a backup that is already on this computer. Without one, nothing can be recovered.",
      can: [
        "Everything that was on the iPhone or iPad when this backup was made, even if you deleted it later",
        "Photos and videos, including those that were in Recently Deleted at that time",
        "Messages that were in Messages → Recently Deleted (iOS 16 and later), as a text file, with their photos",
        "Photos and videos sent in Messages and WhatsApp, the Hidden album, voice memos with their titles, Notes attachments and app documents",
      ],
      cant: [
        "Anything taken or saved after this backup was made",
        "Anything that was already deleted before this backup was made",
        "Backups that are only in iCloud (they live on Apple's servers)",
        "Full-size photos kept only in iCloud (“Optimize iPhone Storage”): at most a small preview",
        "Other deleted messages, and the text of WhatsApp and other app chats",
      ],
      why: "<b>Why:</b> a backup is a copy of the device at one moment. RecovMe reads that copy, so it can only give back what was in it.",
      first: "<b>Important:</b> don't make a new backup of this device yet: it replaces this one. To keep this one safe, open Manage Backups in Finder, iTunes or Apple Devices, right-click it and choose Archive. Check icloud.com → Photos → Recently Deleted too (kept 30 days).",
    },
  };
  const acknowledged = new Set();

  function fillList(el, items) {
    el.innerHTML = items.map((x) => `<li>${esc(x)}</li>`).join("");
  }

  // The first time a kind of phone is picked: say what to expect, and ask to confirm.
  function confirmExpectations(kind) {
    const e = EXPECT[kind];
    if (!e || acknowledged.has(kind)) return Promise.resolve(true);
    return new Promise((resolve) => {
      $("expectTitle").textContent = kind === "android" ? "Before You Start: Android Phones" : "Before You Start: iPhone and iPad";
      $("expectLead").textContent = e.lead;
      fillList($("expectModalCan"), e.can);
      fillList($("expectModalCant"), e.cant);
      $("expectModalFirst").innerHTML = e.first;
      const close = openModal($("expectModal"), (ok) => {
        if (ok === true) acknowledged.add(kind);
        resolve(ok === true);
      }, $("expectOk"));
      $("expectOk").onclick = () => close(true);
      $("expectCancel").onclick = () => close(false);
    });
  }

  const isPhone = (d) => !!d && (d.kind === "android" || d.kind === "ios-backup");
  // The chances check (see chance.rs): "good" | "fair" | "low" | "verylow" | "locked".
  const lowChance = (d) => !!d && !!d.chance && ["low", "verylow", "locked"].includes(d.chance.level);
  const parentOf = (d) => state.groups.find((g) => g.volumes.some((v) => v.id === d.id));
  /** What the drive looks like: a volume looks like the drive it is on. */
  const artKind = (d) => (d.isWholeDisk ? d.kind : parentOf(d)?.disk.kind || d.kind);

  // ───────────────────────────────────────────────────────────── drives
  let launching = true;
  let listed = ""; // what the shelf shows now
  let known = new Set();
  let lastLook = 0;
  let quietAsk = 0; // the look RecovMe does by itself, while it waits for its answer
  let ownAsk = 0; // the one the person asked for
  let asks = 0;
  let shownAsk = 0; // the newest answer on the shelf
  let shownPhones = 0;
  let slowDrive = false; // the last quiet look was slow: no more of them until Refresh

  /**
   * Asks for the drives. `quietly` is the check RecovMe does by itself: no spinning arrow,
   * and phones are left alone (asking for them starts Android's helper program).
   * A drive in trouble can keep the computer waiting for minutes. A quiet look that waits holds
   * back only other quiet looks, so they never pile up; Refresh always works.
   */
  async function loadDrives(quietly) {
    if (quietly ? quietAsk || ownAsk : ownAsk) return;
    const ask = ++asks;
    const began = (lastLook = Date.now());
    const btn = $("btnRefresh");
    let phones = null, late = 0;
    const rest = () => {
      clearTimeout(late);
      if (ownAsk !== ask) return;
      ownAsk = 0;
      btn.classList.remove("spin");
    };
    if (quietly) quietAsk = ask;
    else {
      ownAsk = ask;
      slowDrive = false;
      btn.classList.add("spin");
      late = setTimeout(() => {
        rest();
        if (shownAsk < ask) toast("A drive is slow to answer. The list comes when it does.");
      }, 20000);
      // Phones answer more slowly than drives: list them on their own.
      phones = call("list_phones").catch(() => []).then((p) => {
        if (ask < shownPhones) return;
        shownPhones = ask;
        state.phones = p || [];
        refreshSelection();
      });
    }
    try {
      const groups = await call("list_drives");
      // An answer that comes after a newer one is old news.
      if (ask > shownAsk) {
        shownAsk = ask;
        state.groups = groups;
        refreshSelection();
      }
    } catch (e) {
      if (!quietly && ask > shownAsk) {
        shownAsk = ask;
        listed = "";
        renderDrives(`Couldn't list drives: ${e}`);
      }
    }
    if (quietly) {
      quietAsk = 0;
      slowDrive = Date.now() - began > 8000;
    } else phones.then(rest);
  }

  // A drive that is plugged in appears by itself. On a Mac asking is light. Windows answers
  // through PowerShell, which is heavy, so there it is asked only when you come back to RecovMe.
  function lookAgain(cameBack) {
    if (state.view !== "home" || launching || closeOpenModal || document.hidden || !document.hasFocus()) return;
    if (!cameBack && state.platform !== "macos") return;
    // A drive in trouble is left in peace: then only Refresh asks again.
    if (slowDrive || allDrives().some((d) => d.chance && d.chance.failing)) return;
    if (Date.now() - lastLook > (cameBack ? 20000 : 14000)) loadDrives(true);
  }

  const allDrives = () => [...state.groups.flatMap((g) => [g.disk, ...g.volumes]), ...state.phones];

  function refreshSelection() {
    if (!state.scanning && state.view === "setup" && state.selected && state.selected.kind !== "image" && !state.selected.picked) {
      const found = allDrives().find((d) => d.id === state.selected.id);
      if (found && !found.blocked) {
        state.selected = found;
        renderSetup();
      } else {
        toast(`${state.selected.label} is no longer connected.`);
        goHome();
      }
    }
    renderDrives();
    validate();
  }

  function driveRow(d, isVol) {
    const sub = isVol || isPhone(d) ? d.detail : `${fmtBytes(d.size)} · ${KIND_LABEL[d.kind] || "Drive"}`;
    const flag = d.blocked ? "Action Needed"
      : d.chance && d.chance.level === "locked" ? "Locked"
      : !isVol && !isPhone(d) && (lowChance(d) || d.warning) ? "Low Chance" : "";
    return `<button class="drv${isVol ? " vol" : ""}" data-id="${esc(d.id)}">
      <span class="ico">${isVol ? ICON.volume : ICON[d.kind] || ICON.external}</span>
      <span class="txt"><span class="name">${esc(d.label)}</span><span class="sub">${esc(sub)}</span>${flag ? `<span class="flag">${flag}</span>` : ""}</span>
    </button>`;
  }

  function renderDrives(trouble) {
    const cards = [
      ...state.groups.map((g) => ({ id: g.disk.id, disk: true, html: driveRow(g.disk, false) + g.volumes.map((v) => driveRow(v, true)).join("") })),
      ...state.phones.map((p) => ({ id: p.id, html: driveRow(p, false) })),
    ];
    // Without a drive the first place says why; the last one always opens a file.
    if (trouble) cards.length = 0;
    const why = trouble || (state.groups.length ? "" : "No drives found. Plug one in and it shows up here.");
    const file = `<button class="drv" data-open>
      <span class="ico">${ICON.image}</span>
      <span class="txt"><span class="name">Open a Disk Image…</span><span class="sub">A whole card or drive, saved as one file</span></span>
    </button>`;
    const now = why + cards.map((c) => c.html).join("");
    if (now === listed) return;
    listed = now;
    // A phone is one row high, a drive with its volume two: two phones share a column.
    const columns = [];
    cards.forEach((c, i) => {
      const last = columns[columns.length - 1];
      if (i > state.groups.length && last.length === 1) last.push(c);
      else columns.push([c]);
    });
    columns.push([{ id: "file", html: file }]);
    const cardOf = (c) => `<div class="card${c.disk ? " disk" : ""}" data-form data-card="${esc(c.id)}">${c.html}</div>`;
    const shelf = $("drives");
    const focused = document.activeElement?.dataset?.id;
    shelf.innerHTML = (why ? `<div class="column"><p class="shelf-empty">${esc(why)}</p></div>` : "")
      + columns.map((col) => `<div class="column">${col.map(cardOf).join("")}</div>`).join("");
    // The title and Refresh are as wide as the cards under them.
    $("drivesBox").style.setProperty("--n", columns.length + (why ? 1 : 0));
    if (focused) shelf.querySelector(`[data-id="${CSS.escape(focused)}"]`)?.focus();
    const fresh = [...shelf.querySelectorAll(".card")].filter((el) => !known.has(el.dataset.card));
    known = new Set(["file", ...cards.map((c) => c.id)]);
    if (launching) fresh.forEach((el) => el.classList.add("forming"));
    else if (fresh.length && state.view === "home") formUp(fresh, 760);
  }

  // Point at a drive, and the dots become that drive.
  let homeTimer;
  function bindShelf() {
    const shelf = $("drives");
    shelf.addEventListener("click", (e) => {
      const row = e.target.closest(".drv");
      if (row) "open" in row.dataset ? pickImage() : selectDrive(row.dataset.id);
    });
    let shown = null;
    const over = (e) => {
      const row = e.target.closest(".drv");
      const d = row && ("open" in row.dataset ? { kind: "image", isWholeDisk: true } : allDrives().find((x) => x.id === row.dataset.id));
      if (!d || !dots || launching || state.view !== "home") return;
      clearTimeout(homeTimer);
      const kind = artKind(d);
      if (kind !== shown) drawStage((shown = kind));
    };
    const out = () => {
      clearTimeout(homeTimer);
      homeTimer = setTimeout(() => {
        shown = null;
        if (state.view === "home") drawStage();
      }, 420);
    };
    shelf.addEventListener("pointerover", over);
    shelf.addEventListener("focusin", over);
    shelf.addEventListener("pointerleave", out);
    shelf.addEventListener("focusout", out);
  }

  async function selectDrive(id) {
    if (state.scanning) {
      toast("A scan is running. Stop it first to choose another drive.");
      return;
    }
    const d = allDrives().find((x) => x.id === id);
    if (!d) return;
    if (d.blocked) {
      await dialog(d.kind === "android" ? "Allow This Computer on the Phone" : "One More Step", d.blocked, "OK", true);
      return;
    }
    if (isPhone(d) && !(await confirmExpectations(d.kind))) return;
    if (d.chance && d.chance.level === "locked") {
      await dialog(d.chance.headline, `${d.chance.reason} ${d.chance.tips[0] || ""}`, "OK", true);
      return;
    }
    if (d.isSystem && (lowChance(d) || d.warning)) {
      const why = d.chance ? d.chance.reason : d.warning;
      const ok = await dialog("Scan This Drive Anyway?", `${why} A scan of this drive can take a long time.`, "Scan Anyway");
      if (!ok) return;
    }
    openSetup(d);
  }

  function openSetup(d) {
    $("backupPassword").value = "";
    state.selected = d;
    driveChosen(d);
    show("setup");
    validate();
  }

  // Options that follow the drive: Safe Copy is suggested for a drive Windows
  // reports as failing, and Windows' saved copies are looked up for it.
  function driveChosen(d) {
    $("optSafeCopy").checked = !!(d && d.chance && d.chance.failing && d.kind !== "image");
    if (d && d.chance && d.chance.failing) $("moreBlock").open = true;
    loadSavedCopies(d);
  }

  let savedSeq = 0;
  async function loadSavedCopies(d) {
    const seq = ++savedSeq;
    state.savedCopies = [];
    renderSaved();
    if (state.platform !== "windows" || !d || isPhone(d) || d.kind === "image" || !(d.mountPoints || []).length) return;
    let list = [];
    try {
      list = (await call("list_saved_copies", { mounts: d.mountPoints })) || [];
    } catch (_) {}
    if (seq !== savedSeq) return;
    state.savedCopies = list;
    $("optSaved").checked = list.length > 0;
    renderSaved();
    validate();
  }

  function renderSaved() {
    const list = state.savedCopies || [];
    $("savedBlock").classList.toggle("hidden", !list.length);
    if (!list.length) return;
    const n = list.length;
    $("savedText").textContent =
      `Windows kept ${n === 1 ? "a saved copy" : `${n} saved copies`} of this drive (the latest from ${list[0].made}). ` +
      `Deleted files that are in ${n === 1 ? "it" : "them"} come back whole, with their names and folders. ` +
      "Saved copies are only read, never changed.";
  }

  function renderSetup() {
    const d = state.selected;
    if (!d) return;
    const phone = isPhone(d);
    $("modesBlock").classList.toggle("hidden", phone);
    $("moreBlock").classList.toggle("hidden", phone);
    $("placesBlock").classList.toggle("hidden", d.kind !== "android");
    $("passwordBlock").classList.toggle("hidden", !(d.kind === "ios-backup" && d.encrypted));
    const e = EXPECT[d.kind];
    $("expectBlock").classList.toggle("hidden", !e);
    if (e) {
      fillList($("expectCan"), e.can);
      fillList($("expectCant"), e.cant);
      $("expectWhy").innerHTML = e.why;
      $("expectFirst").innerHTML = e.first;
    }
    $("driveInfo").textContent = d.kind === "android" ? "Nothing on the phone is changed: files are only copied off it." : d.kind === "ios-backup" ? "Nothing in the backup is changed: files are only copied out of it." : "";
    $("driveInfo").classList.toggle("hidden", !phone);
    $("btnStart").textContent = phone ? "Recover Files" : "Start Scan";
    const isVol = !d.isWholeDisk;
    const parent = isVol ? parentOf(d) : null;
    const kind = artKind(d);
    $("driveArt").innerHTML = ICON[kind] || ICON.external;
    $("driveName").textContent = d.label;
    const bits = [];
    if (parent) bits.push(`On ${parent.disk.label}`);
    bits.push(d.detail || fmtBytes(d.size));
    if (!isVol && d.kind !== "image" && state.groups.find((g) => g.disk.id === d.id)?.volumes.length) {
      bits.push("Whole drive: use this after a format or when partitions are missing");
    }
    $("driveMeta").textContent = bits.join(" · ");
    const warning = d.warning || (parent && parent.disk.warning);
    // The chances check: a verdict, the reason, and what to try first.
    const ch = phone ? null
      : d.chance || (warning ? { level: "low", headline: "Low Chance", reason: warning }
      : ["removable", "external", "image"].includes(kind) ? { level: "good", headline: "Good Chance", reason: "" } : null);
    $("chanceBox").classList.toggle("hidden", !ch);
    if (ch) {
      const lit = { good: 4, fair: 3, low: 2, verylow: 1, locked: 0 }[ch.level] ?? 4;
      $("chanceBox").classList.toggle("low", lit < 3);
      [...$("chanceMeter").children].forEach((x, i) => x.classList.toggle("on", i < lit));
      $("driveChance").textContent = ch.headline;
      $("chanceReason").textContent = ch.reason || "";
      fillList($("chanceTips"), ch.tips || []);
    }
    // A backup is the best way back: offer Time Machine where the advice names it.
    const advice = [warning || "", ...((ch && ch.tips) || [])].join(" ");
    $("tmRow").classList.toggle("hidden", !(state.platform === "macos" && /Time Machine/.test(advice)));
    $("safeCopyRow").classList.toggle("hidden", state.platform !== "windows" || d.kind === "image");
    renderSaved();
    if (state.view === "setup") drawStage();
  }

  // ───────────────────────────────────────────────────────────── choices
  /** One of several: a click or the arrow keys choose, and Tab goes past the group. */
  function radios(group, attr, onPick) {
    const items = [...group.querySelectorAll("[role=radio]")];
    const mark = (value) => {
      for (const x of items) {
        const on = x.dataset[attr] === value;
        x.classList.toggle("on", on);
        x.setAttribute("aria-checked", on ? "true" : "false");
        x.tabIndex = on ? 0 : -1;
      }
    };
    items.forEach((x) => x.addEventListener("click", () => {
      mark(x.dataset[attr]);
      onPick(x.dataset[attr]);
    }));
    group.addEventListener("keydown", (e) => {
      const go = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
      if (!go) return;
      e.preventDefault();
      const next = items[(items.findIndex((x) => x.tabIndex === 0) + go + items.length) % items.length];
      next.click();
      next.focus();
    });
    return mark;
  }

  let markMode;
  function markChips() {
    $("chips").querySelectorAll(".kind").forEach((x) => {
      const on = state.categories.has(x.dataset.cat);
      x.classList.toggle("on", on);
      x.setAttribute("aria-pressed", on ? "true" : "false");
    });
    $("places").querySelectorAll(".kind").forEach((x) => {
      const on = state.places.has(x.dataset.place);
      x.classList.toggle("on", on);
      x.setAttribute("aria-pressed", on ? "true" : "false");
    });
  }
  const TIDY = ["optDedupe", "optRename", "optSmall", "optHealth", "optClutter"];
  function remember() {
    store.set("choices", { kinds: [...state.categories], mode: state.mode, tidy: Object.fromEntries(TIDY.map((id) => [id, $(id).checked])) });
  }
  /** The kinds, the scan and the tidying of last time. Never a choice that is about safety. */
  function recall() {
    const c = store.get("choices", null);
    if (!c) return;
    const kinds = ["photos", "videos", "audio", "documents", "archives", "everything"].filter((k) => Array.isArray(c.kinds) && c.kinds.includes(k));
    if (kinds.length) state.categories = new Set(kinds);
    if (["smart", "quick", "deep"].includes(c.mode)) state.mode = c.mode;
    for (const id of TIDY) if (c.tidy && typeof c.tidy[id] === "boolean") $(id).checked = c.tidy[id];
  }

  function bindOptions() {
    const TICK = '<svg class="tick" viewBox="0 0 16 16" aria-hidden="true"><path d="m2.5 8.6 3.6 3.6 7.4-8"/></svg>';
    document.querySelectorAll(".kind").forEach((k) => k.insertAdjacentHTML("beforeend", TICK));
    recall();
    markMode = radios($("modes"), "mode", (mode) => {
      state.mode = mode;
      remember();
      validate();
    });
    markMode(state.mode);
    markChips();
    $("chips").addEventListener("click", (e) => {
      const cat = e.target.closest(".kind")?.dataset.cat;
      if (!cat) return;
      const has = state.categories.has(cat);
      if (cat === "everything") state.categories.clear();
      else state.categories.delete("everything");
      has ? state.categories.delete(cat) : state.categories.add(cat);
      markChips();
      remember();
      drawStage();
      if (dots) dots.sweep();
      validate();
    });
    $("places").addEventListener("click", (e) => {
      const p = e.target.closest(".kind")?.dataset.place;
      if (!p) return;
      state.places.has(p) ? state.places.delete(p) : state.places.add(p);
      markChips();
      validate();
    });
    TIDY.forEach((id) => $(id).addEventListener("change", remember));
    for (const id of ["optWhole", "optUnmount", "optSaved"]) $(id).addEventListener("change", validate);
    $("backupPassword").addEventListener("input", validate);
    $("backupPassword").addEventListener("keydown", (e) => {
      if (e.key === "Enter" && !$("btnStart").disabled) startScan();
    });
  }

  function scanOptions(withPassword) {
    const d = state.selected;
    const encrypted = d.kind === "ios-backup" && d.encrypted;
    return {
      device: d.device,
      deviceLabel: d.label,
      bsdName: d.bsdName || null,
      filesystem: d.filesystem || null,
      isWholeDisk: !!d.isWholeDisk,
      sourceMounts: d.mountPoints || [],
      mode: state.mode,
      wholeArea: $("optWhole").checked,
      categories: [...state.categories],
      outputDir: state.output,
      skipSmall: $("optSmall").checked,
      dedupe: $("optDedupe").checked,
      renamePhotos: $("optRename").checked,
      unmount: state.platform === "macos" && $("optUnmount").checked,
      places: [...state.places],
      password: encrypted && withPassword ? $("backupPassword").value : null,
      checkHealth: $("optHealth").checked,
      hideClutter: $("optClutter").checked,
      savedCopies: state.platform === "windows" && !isPhone(d) && (state.savedCopies || []).length > 0 && $("optSaved").checked,
      safeCopy: state.platform === "windows" && !isPhone(d) && d.kind !== "image" && $("optSafeCopy").checked,
    };
  }
  const kindsInWords = () => {
    if (state.categories.has("everything")) return "all file types";
    const words = ["photos", "videos", "audio", "documents", "archives"].filter((k) => state.categories.has(k)).map((k) => (k === "audio" ? "music" : k));
    return words.length > 1 ? `${words.slice(0, -1).join(", ")} and ${words[words.length - 1]}` : words[0];
  };

  let validateSeq = 0;
  async function validate() {
    if (state.view !== "setup") return;
    const seq = ++validateSeq;
    const d = state.selected;
    const err = $("saveError");
    let ok = !!d && !!state.output && state.categories.size > 0;
    let text = "";
    if (state.categories.size === 0) text = "Choose at least one kind of file to look for.";
    else if (!state.output) text = "Choose where to save the recovered files.";
    if (ok && d.kind === "android" && state.places.size === 0) {
      ok = false;
      text = "Choose at least one place to look in.";
    }
    if (ok && d.kind === "ios-backup" && d.encrypted && !$("backupPassword").value) {
      ok = false;
      text = "Enter the backup's password.";
    }
    if (d && !isPhone(d) && state.mode === "quick" && !d.quickSupported) {
      ok = false;
      text = "Quick Scan can't read deleted names here. Pick a volume under the drive, or use Smart Scan.";
    }
    let problem = "";
    if (ok) {
      try {
        await call("check_output", { opts: scanOptions() });
      } catch (e) {
        problem = String(e);
        ok = false;
        text = "Choose a save folder on another drive.";
      }
    }
    if (seq !== validateSeq || state.view !== "setup") return;
    say(err, problem);
    err.classList.toggle("hidden", !problem);
    if (ok) {
      const modeName = { smart: "Smart Scan", quick: "Quick Scan", deep: "Deep Scan" }[state.mode];
      const what = kindsInWords();
      text =
        d.kind === "android" ? `Copy deleted and forgotten ${what} from the phone.`
        : d.kind === "ios-backup" ? `Get ${what} out of the backup.`
        : `${modeName} for ${what}.`;
    }
    say($("barText"), text);
    $("btnStart").disabled = !ok;
  }

  // ───────────────────────────────────────────────────────────── screens
  const VIEW = { home: "viewHome", setup: "viewSetup", scan: "viewScan", done: "viewDone" };
  // What comes in one after the other, once the dots have made the rest.
  const COMES_IN = {
    home: ".lead, .stop, .shelf-head, .home-foot",
    setup: ".side > *:not(.stage), .choices > .block",
    scan: ".scan-info > *, .map, .live",
    done: "h1, .meta, #doneNotes, .next, .result, #donePhotos, .coffee, .family",
  };

  function show(view) {
    const before = state.view;
    state.view = view;
    for (const [k, id] of Object.entries(VIEW)) $(id).classList.toggle("hidden", k !== view);
    const steps = Object.keys(VIEW);
    document.querySelectorAll("#trail li").forEach((li, i) => {
      const at = steps.indexOf(view);
      li.classList.toggle("been", i < at);
      li.classList.toggle("now", i === at);
      i === at ? li.setAttribute("aria-current", "step") : li.removeAttribute("aria-current");
    });
    $("bar").classList.toggle("hidden", view === "home");
    $("btnStart").classList.toggle("hidden", view !== "setup");
    $("btnStop").classList.toggle("hidden", view !== "scan");
    $("btnOpen").classList.toggle("hidden", view !== "done" || !state.total);
    $("btnAgain").classList.toggle("hidden", view !== "done");
    $("btnMissing").classList.toggle("hidden", view !== "done" || !state.total);
    if (view === "setup") renderSetup();
    if (view === "scan") {
      const d = state.selected;
      $("barText").textContent =
        d && d.kind === "android" ? "Keep the phone connected and unlocked. Stopping keeps everything copied so far."
        : d && d.kind === "ios-backup" ? "Stopping keeps everything copied so far."
        : "Keep the drive connected. Stopping keeps everything found so far.";
    }
    if (before === view) return;
    const el = $(VIEW[view]);
    el.scrollTop = 0;
    if (view === "setup") el.querySelectorAll(".side, .choices").forEach((x) => (x.scrollTop = 0));
    if (view !== "setup" && view !== "home") drawStage();
    if (view === "home" && !launching) drawStage();
    if (before) {
      const formed = [...el.querySelectorAll("[data-form]")].filter((x) => x.getClientRects().length && x.dataset.form !== "words");
      if (formed.length) formUp(formed, 520);
      const h = el.querySelector("h1");
      h.tabIndex = -1;
      h.focus({ preventScroll: true });
    }
    comeIn(view);
  }
  function comeIn(view) {
    const el = $(VIEW[view]);
    el.classList.remove("enter");
    el.querySelectorAll(COMES_IN[view]).forEach((x, i) => {
      x.classList.add("in");
      x.style.setProperty("--i", Math.min(i, 9));
    });
    void el.offsetWidth; // so the entrance plays again
    el.classList.add("enter");
  }

  function goHome() {
    state.selected = null;
    state.run = null;
    state.savedCopies = [];
    $("backupPassword").value = "";
    show("home");
  }

  // ───────────────────────────────────────────────────────────── the drive map
  /**
   * The drive from its beginning to its end, as dots: what has been read, and where files
   * were found. The scan says how far it is and how many files it has; nothing is made up.
   */
  const DriveMap = {
    COLS: 100, ROWS: 5, size: 0, at: -1, pass: null, phase: "", files: 0, read: 0, found: new Uint32Array(500),
    reset(size, files) {
      Object.assign(this, { size: size || 0, at: -1, pass: null, phase: "", files: files || 0, read: 0 });
      this.found.fill(0);
      this.draw();
    },
    /** News from the scan. Answers the column where new files were found, or -1. */
    news(ev) {
      const more = Math.max(0, ev.filesFound - this.files);
      this.files = Math.max(this.files, ev.filesFound);
      if (ev.percent == null || !(ev.phase === "deep" || (ev.phase === "image" && ev.pass === 1))) return -1;
      const n = this.found.length;
      const at = Math.min(n - 1, Math.floor((ev.percent / 100) * n));
      // A new round reads from the beginning. What was found stays on the map.
      if (ev.phase !== this.phase || ev.pass !== this.pass || at < this.at) this.read = 0;
      this.phase = ev.phase;
      this.pass = ev.pass;
      this.at = at;
      this.read = Math.max(this.read, ev.percent >= 100 ? n : at);
      this.found[at] += more;
      this.draw();
      return more ? at : -1;
    },
    draw() {
      const canvas = $("map");
      const box = canvas.getBoundingClientRect();
      if (!box.width) return;
      const P = PALETTE[lookNow()];
      const css = (c, a = 1) => `rgba(${c.map((v) => Math.round(v * 255)).join(",")},${a})`;
      const sharp = Math.min(window.devicePixelRatio || 1, 2);
      canvas.width = Math.round(box.width * sharp);
      canvas.height = Math.round(box.height * sharp);
      const pen = canvas.getContext("2d");
      pen.scale(sharp, sharp);
      const px = box.width / this.COLS, py = box.height / this.ROWS;
      const r = Math.min(px, py) / 2;
      for (let i = 0; i < this.found.length; i++) {
        const x = (Math.floor(i / this.ROWS) + 0.5) * px, y = ((i % this.ROWS) + 0.5) * py;
        const files = this.found[i];
        const now = i === this.at && this.read < this.found.length;
        pen.fillStyle = now ? css(P.cream) : files ? css(P.amber) : i < this.read ? css(P.teal, 0.8) : css(P.quiet);
        pen.beginPath();
        pen.arc(x, y, now ? r * 0.95 : files ? r * Math.min(0.95, 0.66 + Math.log10(files + 1) * 0.14) : i < this.read ? r * 0.52 : r * 0.36, 0, 7);
        pen.fill();
      }
    },
    bind() {
      const canvas = $("map"), tip = $("mapTip");
      canvas.addEventListener("pointermove", (e) => {
        const box = canvas.getBoundingClientRect();
        const col = Math.min(this.COLS - 1, Math.max(0, Math.floor(((e.clientX - box.left) / box.width) * this.COLS)));
        // A place on the map is small: count what lies right beside it too.
        let files = 0;
        for (let c = Math.max(0, col - 1); c <= Math.min(this.COLS - 1, col + 1); c++)
          for (let r = 0; r < this.ROWS; r++) files += this.found[c * this.ROWS + r];
        const where = this.size ? `About ${fmtBytes((this.size * (col + 0.5)) / this.COLS)} in` : `About ${col}% in`;
        const what = files ? `${count(files, "file", "files")} found near here` : col * this.ROWS < this.read ? "read, nothing found here" : "not read yet";
        tip.textContent = `${where} · ${what}`;
        tip.classList.remove("hidden");
        tip.style.left = `${Math.min(Math.max(0, e.clientX - box.left - tip.offsetWidth / 2), box.width - tip.offsetWidth)}px`;
      });
      canvas.addEventListener("pointerleave", () => tip.classList.add("hidden"));
      window.addEventListener("resize", () => state.view === "scan" && this.draw());
    },
  };

  // ───────────────────────────────────────────────────────────── the scan
  /** What the ring and the number in it say now. */
  const scanNow = { percent: null, text: "0" };
  let tick;
  let lastBurst = 0;

  async function startScan() {
    const opts = scanOptions(true);
    const d = state.selected;
    const phone = isPhone(d);
    if (opts.safeCopy) {
      const size = d.size ? ` (${fmtBytes(d.size)})` : "";
      const ok = await dialog(
        "Make a Safe Copy First?",
        `RecovMe will read the drive once and save a copy of all of it${size} in the save folder, then search that copy. It takes a while, but the failing drive is read only once. You can delete the copy when you have your files.`,
        "Start Safe Copy"
      );
      if (!ok) return;
    }
    state.run = { ...opts, password: null, oldFolders: false };
    state.lastPhase = null;
    state.total = 0;
    $("btnStart").disabled = true;
    $("liveGrid").innerHTML = '<p class="empty">Photos appear here as soon as they are found.</p>';
    $("liveGrid").inert = false;
    $("scanTitle").textContent = phone ? `Recovering From ${d.label}` : `Scanning ${d.label}`;
    $("scanLabel").textContent = "Getting ready…";
    $("scanDetail").textContent = state.platform === "macos" && !phone ? "Your Mac will ask for your password so RecovMe can read the drive." : "";
    $("statEta").textContent = "—";
    $("statEnd").textContent = "";
    $("statElapsed").textContent = "0:00";
    $("mapBlock").classList.toggle("hidden", phone || (state.mode === "quick" && !opts.safeCopy));
    showProgress(null, 0, "");
    renderPhases(null);
    show("scan");
    DriveMap.reset(d.size, 0);
    $("btnStop").disabled = false;
    $("btnStop").textContent = "Stop";
    try {
      state.sessionDir = await call("start_scan", { opts });
      if (state.platform === "windows" && !phone) markUnfinished(state.sessionDir);
      // The backup's password has been handed over: don't keep it on screen.
      opts.password = null;
      $("backupPassword").value = "";
    } catch (e) {
      show("setup");
      validate();
      dialog("Couldn't Start the Scan", String(e), "OK", true);
      return;
    }
    state.scanning = true;
    showUpdateBar();
    state.startedAt = Date.now();
    clearInterval(tick);
    tick = setInterval(() => ($("statElapsed").textContent = fmtDur((Date.now() - state.startedAt) / 1000)), 1000);
  }

  function renderPhases(current) {
    const list = [];
    const d = state.selected;
    if (isPhone(d)) {
      list.push(["copy", d.kind === "android" ? "Copy From Phone" : "Read Backup"]);
    } else {
      if (state.run && state.run.safeCopy) list.push(["image", "Safe Copy"]);
      if (state.run && state.run.savedCopies) list.push(["saved", "Saved Copies"]);
      if (state.mode !== "deep") list.push(["quick", "Quick Scan"]);
      if (state.mode !== "quick") list.push(["deep", "Deep Scan"]);
      // Shown once the scan says it looks in old folders (FAT and exFAT drives).
      if (state.run && state.run.oldFolders) list.push(["names", "Old Folders"]);
    }
    list.push(["organize", "Organize"]);
    const at = list.findIndex((x) => x[0] === current);
    const html = list.map(([k, label], i) => `<li class="${k === current ? "now" : at > i ? "ok" : ""}">${label}</li>`).join("");
    if ($("phases").innerHTML !== html) $("phases").innerHTML = html;
  }

  /** The ring, the number in it, the plain bar behind them, and the Dock or taskbar icon. */
  function showProgress(percent, files, phase) {
    const text = percent == null ? fmtNum(files) : `${Math.floor(percent)}%`;
    say($("statFiles"), fmtNum(files));
    say($("stageWord"), percent == null ? "files found" : { image: "copied", copy: "copied", organize: "organized" }[phase] || "searched");
    say($("statPercent"), text);
    $("statPercent").classList.toggle("long", text.length > 5);
    const bar = $("progress");
    bar.classList.toggle("indet", percent == null);
    percent == null ? bar.removeAttribute("aria-valuenow") : bar.setAttribute("aria-valuenow", Math.floor(percent));
    $("progressFill").style.width = percent == null ? "" : `${percent.toFixed(1)}%`;
    const step = (p) => (p == null ? -1 : Math.floor(p * 2));
    if (text === scanNow.text && step(percent) === step(scanNow.percent)) return;
    scanNow.percent = percent;
    scanNow.text = text;
    if (state.view === "scan") drawStage();
    askWindow((w) => w.setProgressBar(percent == null ? { status: "indeterminate" } : { status: "normal", progress: Math.floor(percent) }));
  }
  const iconAtRest = () => askWindow((w) => w.setProgressBar({ status: "none" }));

  /** Something was found: a few dots jump up where it lay. Not more often than every 4 seconds. */
  function cheer(at, tone) {
    if (!dots || Date.now() - lastBurst < 4000) return;
    lastBurst = Date.now();
    const map = $("map").getBoundingClientRect();
    const main = document.querySelector(".main").getBoundingClientRect();
    const onMap = at >= 0 && map.width && map.bottom < main.bottom;
    const box = onMap ? map : $("stageScan").getBoundingClientRect();
    if (onMap) dots.burst(box.left + ((Math.floor(at / DriveMap.ROWS) + 0.5) / DriveMap.COLS) * box.width, box.top + box.height / 2, tone, 0.8);
    else dots.burst(box.left + box.width / 2, box.top + box.height / 2, tone, 1);
  }

  function onEvent(ev) {
    if (!state.scanning) return;
    if (ev.type === "progress") {
      say($("scanLabel"), ev.label);
      say($("scanDetail"), ev.detail || "");
      const before = DriveMap.files;
      const at = DriveMap.news(ev);
      if (ev.filesFound > before && ev.phase !== "organize") cheer(at, "amber");
      showProgress(ev.percent == null ? null : ev.percent, ev.filesFound, ev.phase);
      say($("statEta"), fmtEta(ev.etaSecs));
      say($("statEnd"), fmtEnd(ev.etaSecs));
      if (ev.phase === "names" && state.run) state.run.oldFolders = true;
      if (ev.phase !== "starting") renderPhases(ev.phase);
      if (ev.phase !== state.lastPhase) {
        state.lastPhase = ev.phase;
        if (dots) dots.sweep();
        if (ev.phase === "image") {
          $("barText").textContent = "Keep the drive connected. Stopping keeps the copy made so far, but then nothing is searched.";
        } else if (state.run && state.run.safeCopy && (ev.phase === "quick" || ev.phase === "deep")) {
          $("barText").textContent = "The search now reads the copy, not the drive. Stopping keeps everything found so far.";
        }
      }
      if (ev.phase === "organize" && !$("btnStop").disabled) {
        // Stopping now would change nothing; the files are being saved. They move to
        // their new folders, so the pictures on the shelf can't be opened any more.
        $("btnStop").disabled = true;
        $("btnStop").textContent = "Saving…";
        $("liveGrid").inert = true;
        if (closeOpenModal) closeOpenModal(false);
      }
    } else if (ev.type === "files") {
      addThumbs($("liveGrid"), ev.files, 30, true);
      cheer(DriveMap.at, "photos");
    } else if (ev.type === "done") {
      markUnfinished(null);
      finish(ev);
    } else if (ev.type === "error") {
      markUnfinished(null);
      state.scanning = false;
      iconAtRest();
      showUpdateBar();
      clearInterval(tick);
      show("setup");
      validate();
      dialog(isPhone(state.selected) ? "Couldn't Finish" : "The Scan Stopped", ev.message, "OK", true);
    }
  }

  /** `photos` are paths, or { path, name } as the scan sends them. */
  function addThumbs(grid, photos, max, prepend) {
    for (const f of photos) {
      const path = f.path || f;
      const b = document.createElement("button");
      b.className = "thumb new";
      b.dataset.tone = "photos";
      b.photo = { path, name: f.name || nameOf(path) };
      b.setAttribute("aria-label", `Open ${b.photo.name}`);
      const img = document.createElement("img");
      img.loading = "lazy";
      img.alt = "";
      img.decoding = "async";
      img.src = imgSrc(path);
      // A photo this screen can't draw shows our picture of a photo.
      img.onerror = () => (b.innerHTML = ICON["pic-photos"]);
      img.onload = () => grid.querySelector(".empty")?.remove();
      b.appendChild(img);
      b.onclick = () => openViewer(grid, b);
      prepend ? grid.prepend(b) : grid.appendChild(b);
    }
    [...grid.querySelectorAll(".thumb")].slice(max).forEach((x) => x.remove());
  }

  /** Videos, music and documents that came back, by name. A click shows the file in its
      folder: RecovMe never opens a recovered file by itself. */
  function showFinds(files) {
    const KIND = { videos: "Video", audio: "Audio", documents: "Document", archives: "Archive" };
    // One of every kind first: a small window has room for three.
    const turn = {}, order = new Map(files.map((f) => [f, (turn[f.category] = (turn[f.category] || 0) + 1)]));
    files = [...files].sort((a, b) => order.get(a) - order.get(b));
    $("doneFiles").innerHTML = files.map((f, i) => `<button class="tile find" data-form data-i="${i}" title="${esc(f.name)} (Show in Folder)">
        <span class="ico">${ICON["pic-" + f.category] || ICON.other}</span>
        <span class="lbl">${esc(f.name)}<small>${esc(KIND[f.category] || "File")} · ${fmtBytes(f.size)}</small></span></button>`).join("");
    $("doneFiles").querySelectorAll(".find").forEach((el) => (el.onclick = () => {
      const { path } = files[+el.dataset.i];
      openPath(path.slice(0, cutAt(path)));
    }));
  }

  // A photo, as large as the window. The arrow keys go to the next one.
  function openViewer(grid, first) {
    let now = first;
    const all = () => [...grid.querySelectorAll(".thumb")];
    const paint = () => {
      const list = all();
      const i = list.indexOf(now);
      $("viewerImg").src = imgSrc(now.photo.path);
      $("viewerImg").alt = now.photo.name;
      $("viewerName").textContent = now.photo.name;
      $("viewerCount").textContent = i < 0 ? "" : `${i + 1} of ${list.length}`;
    };
    const go = (by) => {
      const list = all();
      if (!list.length) return;
      now = list[(list.indexOf(now) + by + list.length) % list.length];
      paint();
    };
    const keys = (e) => {
      const by = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
      if (!by) return;
      e.preventDefault();
      go(by);
    };
    const v = $("viewer");
    const close = openModal(v, () => {
      document.removeEventListener("keydown", keys);
      $("viewerImg").removeAttribute("src");
    }, $("viewerClose"));
    document.addEventListener("keydown", keys);
    $("viewerClose").onclick = () => close();
    $("viewerPrev").onclick = () => go(-1);
    $("viewerNext").onclick = () => go(1);
    $("viewerFolder").classList.toggle("hidden", state.view !== "done");
    $("viewerFolder").onclick = () => openPath(now.photo.path.slice(0, cutAt(now.photo.path)));
    v.onclick = (e) => {
      if (e.target === v || e.target.tagName === "FIGURE") close();
    };
    paint();
  }

  // ───────────────────────────────────────────────────────────── what came back
  function finish(s) {
    if (closeOpenModal) closeOpenModal(false);
    state.scanning = false;
    state.total = s.total;
    clearInterval(tick);
    iconAtRest();
    if (!document.hasFocus()) askWindow((w) => w.requestUserAttention(T.window.UserAttentionType.Informational));
    showUpdateBar();
    state.sessionDir = s.sessionDir;
    const label = state.selected ? state.selected.label : "the drive";
    $("doneTotal").textContent = s.total ? fmtNum(s.total) : "";
    $("donePlain").textContent = fmtNum(s.total);
    $("donePlain").classList.toggle("none", !s.total);
    $("doneWord").textContent = !s.total ? "No Files Found" : s.total === 1 ? "File Recovered" : "Files Recovered";
    $("doneEyebrow").textContent = s.stopped ? "Stopped early. Here is everything found until then." : `Finished in ${fmtDur(s.elapsedSecs)}`;
    const bits = s.total ? [`${fmtBytes(s.totalBytes)} restored from ${label}`] : [`Nothing on ${label} was changed.`];
    const aside = s.total ? [] : bits;
    if (s.duplicatesRemoved) aside.push(`${count(s.duplicatesRemoved, "duplicate", "duplicates")} removed`);
    if (s.smallSetAside) aside.push(`${count(s.smallSetAside, "tiny thumbnail", "tiny thumbnails")} set aside`);
    if (s.erased) aside.push(`${count(s.erased, "empty file", "empty files")} set aside`);
    if (s.stillOnDrive) aside.push(`${count(s.stillOnDrive, "file", "files")} still on the drive left out`);
    if (s.clutter) aside.push(`${count(s.clutter, "system file", "system files")} set aside`);
    if (s.total && !s.stopped) bits.push($("doneEyebrow").textContent.toLowerCase());
    $("viewDone").classList.toggle("won", !!s.total);
    $("doneEyebrow").classList.toggle("hidden", !!s.total && !s.stopped);
    $("missAside").classList.toggle("hidden", !aside.length || !s.total);
    $("missAsideText").textContent = aside.join(" · ");
    $("doneSub").textContent = bits.join(" · ");
    $("doneNotes").innerHTML = (s.notes || []).map((n) => `<p class="note">${esc(n)}</p>`).join("");

    const rows = [];
    if (s.savedCopies) {
      rows.push({ icon: "saved", tone: "teal", label: "From Windows' Saved Copies", sub: "Whole files with their names", count: s.savedCopies, path: s.savedCopiesPath });
    }
    if (s.originalNames) {
      rows.push({ icon: "names", tone: "teal", label: "With Original Names", sub: "Real names and folders", count: s.originalNames, path: s.originalNamesPath });
    }
    for (const c of s.categories || []) {
      rows.push({ icon: c.key, tone: c.key, label: c.label, sub: fmtBytes(c.bytes), count: c.count, path: c.path });
    }
    $("results").innerHTML = rows
      .map((r, i) => `<button class="tile result" data-form data-tone="${esc(r.tone)}" data-i="${i}" title="Open the folder">
          <span class="ico">${ICON["pic-" + r.icon] || ICON[r.icon] || ICON.other}</span>
          <span class="lbl">${esc(r.label)}<small>${esc(r.sub)}</small></span>
          <span class="cnt">${fmtNum(r.count)}</span></button>`)
      .join("");
    $("results").style.setProperty("--cols", rows.length === 4 || rows.length === 2 ? 2 : Math.min(3, rows.length || 1));
    $("results").classList.toggle("hidden", !rows.length);
    $("viewDone").classList.toggle("full", rows.length > 6 || (s.notes || []).length > 0);
    $("results").querySelectorAll(".result").forEach((el) => (el.onclick = () => openPath(rows[+el.dataset.i].path)));
    $("doneGrid").innerHTML = "";
    const photos = s.samplePhotos || [], files = s.sampleFiles || [];
    addThumbs($("doneGrid"), photos, 24, false);
    showFinds(files);
    $("lookTitle").textContent = files.length ? "A Look at Your Files" : "A Look at Your Photos";
    $("donePhotos").classList.toggle("hidden", !photos.length && !files.length);
    // Only after a scan that brought files back.
    $("coffeeNote").classList.toggle("hidden", !(s.total > 0 && DONATE_URL));
    $("family").classList.toggle("hidden", !s.total);
    Family.rest();
    showHealth(s);
    whatNext(s);
    if (s.total) addPast(s, label);
    show("done");
    $("barText").textContent = s.total ? "Check the important files, then back them up." : "";
  }

  /**
   * Our other apps stand on a dotted trail, like the files in the RecovMe icon, and the trail ends
   * in an arrow to dcegno.com. It lights up once when it comes into view; after that it lights up
   * as far as the app you point at. Nothing is loaded from the internet: a click opens the browser.
   */
  const Family = (() => {
    const SITE = "https://www.dcegno.com/";
    const REST = "A click opens your browser.";
    const APPS = [
      ["scantuary", "Scantuary", "iPhone and iPad", "Scan papers. Keep them private.", "scantuary"],
      ["liubo", "Liubo", "iPhone and iPad", "The lost board game of ancient China.", "liubo"],
      ["chelvie", "Chelvie's World", "Play now", "A gentle world where children draw, learn and play.", "worldofchelvie"],
      ["cantofi", "CantoFi", "Coming soon", "Your own music, lit up.", "cantofi"],
      ["nexpiry", "Nexpiry", "Coming soon", "Every important document, in one safe place.", "apps/nexpiry"],
    ];
    // Two rows with a bend: along the top, round, and back to dcegno.com.
    const W = 364, H = 226, X = [62, 182, 302], TOP = 38, LOW = 150, R = (LOW - TOP) / 2, FROM = 6, END = 112, STEP = 11.5;
    const ROW = X[2] - FROM, BEND = Math.PI * R, TO = ROW + BEND + X[2] - END;
    const at = (d) => {
      if (d <= ROW) return [FROM + d, TOP + 5 * Math.sin(d / 28)];
      if (d <= ROW + BEND) { const t = (d - ROW) / R; return [X[2] + R * Math.sin(t), TOP + R - R * Math.cos(t)]; }
      return [X[2] - (d - ROW - BEND), LOW];
    };
    const spot = (i) => (i < 3 ? X[i] - FROM : ROW + BEND + X[2] - X[5 - i]);
    let dots = [];
    const light = (upTo) => dots.forEach((d) => d.el.classList.toggle("on", d.x <= upTo));
    const rest = () => {
      $("familyText").textContent = REST;
      light(1e4);
    };
    function bind() {
      const box = $("familyTrail"), rows = [];
      for (let d = 0; d <= TO; d += STEP) rows.push([d, ...at(d), 1.4 + 2.7 * (d / TO)]);
      // The head of the arrow.
      for (let k = 1; k <= 2; k++) rows.push([TO, END - 8 + k * 8, LOW - k * 8, 4.1], [TO, END - 8 + k * 8, LOW + k * 8, 4.1]);
      rows.push([TO, END - 8, LOW, 4.4]);
      const mix = (t) => `rgb(${[[240, 249], [127, 166], [90, 43]].map(([a, b]) => Math.round(a + (b - a) * t)).join(" ")})`;
      $("familyDots").innerHTML = rows.map(([d, x, cy, r]) => `<circle cx="${x.toFixed(1)}" cy="${cy.toFixed(1)}" r="${r.toFixed(1)}" style="--c:${mix(d / TO)};--at:${Math.round(d * 1.3)}ms"/>`).join("");
      dots = [...$("familyDots").children].map((el, i) => ({ el, x: rows[i][0] }));
      APPS.forEach(([pic, name, where, line, page], i) => {
        const b = document.createElement("button");
        b.className = "family-app";
        b.style.cssText = `left:${(at(spot(i))[0] / W) * 100}%;top:${(at(spot(i))[1] / H) * 100}%;--turn:${[-7, 6, -5, 7, -6][i]}deg;--at:${Math.round(spot(i) * 1.3)}ms`;
        b.innerHTML = `<img src="apps/${pic}.jpg" alt="" width="68" height="68"/><b>${esc(name)}</b><small>${esc(where)}</small>`;
        b.setAttribute("aria-label", `${name}. ${line} ${where}. Opens your browser.`);
        const point = () => {
          $("familyText").textContent = `${name}: ${line}`;
          light(spot(i));
        };
        b.onpointerenter = b.onfocus = point;
        b.onpointerleave = b.onblur = rest;
        b.onclick = () => openUrl(SITE + page);
        box.insertBefore(b, $("btnDcegno"));
      });
      $("btnDcegno").onclick = () => openUrl(SITE);
      new IntersectionObserver(([e]) => {
        if (e.isIntersecting && !box.classList.contains("seen")) {
          box.classList.add("seen");
          setTimeout(() => box.classList.add("calmed"), 1700);
        }
      }, { threshold: 0.5 }).observe(box);
    }
    return { bind, rest };
  })();

  /** The share of the checked files that open completely: counted, never guessed. */
  function showHealth(s) {
    const checked = s.healthChecked || 0, bad = (s.partlyDamaged || 0) + (s.cantOpen || 0);
    $("doneHealth").classList.toggle("hidden", !checked);
    if (!checked) return;
    // Rounded down: 100% is only said when every one of them opens.
    const share = Math.max(0, Math.floor(((checked - bad) / checked) * 100));
    $("healthShare").textContent = `${share}%`;
    $("healthBar").style.width = `${share}%`;
    $("healthText").textContent = `${fmtNum(checked - bad)} of ${fmtNum(checked)} checked file${checked === 1 ? "" : "s"}`;
    for (const [n, word, path] of [[s.partlyDamaged, "partly damaged", s.partlyDamagedPath], [s.cantOpen, "can't be opened", s.cantOpenPath]]) {
      if (!n) continue;
      const b = document.createElement("button");
      b.className = "aside-link";
      b.textContent = `${fmtNum(n)} ${word}`;
      b.title = "Open the folder";
      b.onclick = () => openPath(path);
      $("healthText").append(" · ", b);
    }
  }

  $("btnMissing").onclick = () => {
    const close = openModal($("missModal"), () => {}, $("missClose"));
    $("missClose").onclick = () => close();
  };

  /** What else can be done, and one button that does it where RecovMe can. */
  function whatNext(s) {
    const d = state.selected, run = state.run || {};
    $("doneNext").classList.toggle("hidden", !d);
    if (!d) return;
    $("nextTitle").textContent = "What to Try Next";
    // After a good scan the tips wait behind one button; when nothing came back they are the screen.
    if (s.total) $("missTips").append($("nextList"), $("btnTryAgain"));
    else $("doneNext").append($("nextList"), $("btnTryAgain"));
    const tips = [];
    let label = "", again = null;
    if (s.stopped) tips.push("The scan was stopped before it was finished. Let it run to the end to search everything.");
    if (d.kind === "android") {
      tips.push("Look in the Trash of the phone's Gallery or Google Photos app, and at photos.google.com → Trash.");
      tips.push("If the phone has a memory card, take it out and scan it in a card reader.");
    } else if (d.kind === "ios-backup") {
      tips.push("Try an older backup: this one was made after the files were deleted, or never had them.");
      tips.push("Look at icloud.com → Photos → Recently Deleted.");
    } else {
      if (run.mode === "quick") {
        tips.push("Quick Scan only reads the drive's file table. Smart Scan also searches every block.");
        [label, again] = ["Try Smart Scan", () => ((state.mode = "smart"), markMode("smart"))];
      } else if (run.wholeArea === false && !(d.isWholeDisk && !d.filesystem && d.kind !== "image")) {
        tips.push("Only free space was searched. Search the whole drive to find the most.");
        [label, again] = ["Search the Whole Drive", () => ($("optWhole").checked = true)];
      }
      if (!state.categories.has("everything")) {
        tips.push(`Only ${kindsInWords()} ${state.categories.size === 1 && state.categories.has("audio") ? "was" : "were"} looked for. Your files may be of another kind.`);
        if (!again) [label, again] = ["Look for All File Types", () => ((state.categories = new Set(["everything"])), markChips())];
      }
      if (!d.isWholeDisk) tips.push("The files may have been in another part of this drive. Go back and choose the whole drive.");
      if (s.total && !tips.length) tips.push("Everything RecovMe can search has been searched. The same scan again finds the same files.");
      tips.push("Look for a backup: Time Machine, File History, OneDrive, iCloud or Google Drive.");
      tips.push("Can't be replaced? Stop using the drive and ask a data recovery lab before anything else is saved on it.");
    }
    fillList($("nextList"), tips);
    const b = $("btnTryAgain");
    b.classList.toggle("hidden", !again);
    b.classList.toggle("primary", !s.total);
    b.textContent = label;
    b.onclick = () => {
      if (closeOpenModal) closeOpenModal(false);
      again();
      remember();
      show("setup");
      validate();
    };
  }

  // ───────────────────────────────────────────────────────────── past recoveries
  // Kept only on this computer, so the files of a scan can be found again.
  const pastList = () => {
    const list = store.get("past", []);
    return Array.isArray(list) ? list.filter((p) => p && typeof p.dir === "string") : [];
  };
  function addPast(s, label) {
    const d = state.selected || {};
    const one = { label, kind: d.kind ? artKind(d) : "external", total: s.total, bytes: s.totalBytes, dir: s.sessionDir, date: Date.now(), stopped: !!s.stopped };
    store.set("past", [one, ...pastList().filter((p) => p.dir !== one.dir)].slice(0, 30));
  }
  function renderPast() {
    const list = pastList();
    $("pastClear").classList.toggle("hidden", !list.length);
    $("pastList").innerHTML = list.length
      ? list.map((p, i) => `<div class="past">
          <span class="ico">${ICON[p.kind] || ICON.external}</span>
          <div class="txt"><b>${esc(p.label)}</b><span>${count(p.total, "file", "files")} · ${fmtBytes(p.bytes)}<br />${esc(new Date(p.date).toLocaleDateString([], { day: "numeric", month: "long", year: "numeric" }))}${p.stopped ? " · Stopped early" : ""}</span></div>
          <button class="btn" data-open="${i}">Open</button>
          <button class="quiet only" data-drop="${i}" aria-label="Take ${esc(p.label)} off the list">${ICON.close}</button>
        </div>`).join("")
      : '<p class="past-empty">Nothing yet. When a scan brings files back, you find them here again.</p>';
  }
  function openPast() {
    renderPast();
    openSheet($("pastModal"), $("pastClose"));
    $("pastList").onclick = (e) => {
      const open = e.target.closest("[data-open]"), drop = e.target.closest("[data-drop]");
      const list = pastList();
      if (open && list[+open.dataset.open]) openPath(list[+open.dataset.open].dir);
      if (drop) {
        list.splice(+drop.dataset.drop, 1);
        store.set("past", list);
        renderPast();
        $("pastClose").focus();
      }
    };
    $("pastClear").onclick = () => {
      store.set("past", []);
      renderPast();
      $("pastClose").focus();
    };
  }

  // ───────────────────────────────────────────────────────────── settings
  let markLook;
  function openSettings() {
    markLook(look);
    $("optMotion").checked = !lessMotion.matches && store.get("motion", true) !== false;
    $("optMotion").disabled = lessMotion.matches;
    $("motionText").textContent = lessMotion.matches
      ? "This computer asks apps for less movement, so RecovMe stays still."
      : "Turn off for a still picture. The dots rest by themselves when nothing happens.";
    $("optAutoUpdate").checked = autoUpdateOn();
    showUpdateState();
    openSheet($("settingsModal"), $("settingsClose"));
  }
  function bindSettings() {
    markLook = radios($("looks"), "value", (v) => {
      look = v;
      store.set("look", v);
      applyLook();
    });
    lightSystem.addEventListener?.("change", applyLook);
    lessMotion.addEventListener?.("change", applyMotion);
    $("optMotion").onchange = () => {
      store.set("motion", $("optMotion").checked);
      applyMotion();
    };
    $("optAutoUpdate").onchange = () => {
      try { localStorage.setItem(AUTO_UPDATE_KEY, $("optAutoUpdate").checked ? "on" : "off"); } catch (_) {}
    };
    $("btnUpdates").onclick = async () => {
      if (pendingUpdate) {
        if (closeOpenModal) closeOpenModal();
        return installUpdate();
      }
      $("btnUpdates").disabled = true;
      $("updateState").textContent = "Checking for a newer version…";
      try {
        await checkUpdate(false);
        showUpdateState(true);
      } catch (_) {
        $("updateState").textContent = "Couldn't reach GitHub to check for updates. Check the internet connection and try again.";
      }
      $("btnUpdates").disabled = false;
    };
    $("btnPhoneHelp2").onclick = openPhoneHelp;
    $("btnAbout").onclick = openAbout;
    // The official site, where genuine copies come from.
    $("btnOfficial").onclick = () => openUrl("https://recovme.app/");
    $("btnSupport").onclick = openDonate;
    $("btnSupport").classList.toggle("hidden", !DONATE_URL);
  }

  function showSavePath(p) {
    const el = $("savePath");
    if (!p) { el.textContent = "Choose a folder"; return; }
    const trimmed = p.replace(/[\\/]+$/, "");
    const cut = cutAt(trimmed);
    const parent = cut > 0 ? trimmed.slice(0, cut) : "";
    el.innerHTML = `<b>${esc(trimmed.slice(cut + 1) || p)}</b>${parent ? `<span>${esc(parent)}</span>` : ""}`;
    $("btnPick").title = p;
    const cloud = /onedrive|icloud|mobile documents|dropbox|google ?drive|cloudstorage|box sync/i.test(p);
    $("saveCloud").classList.toggle("hidden", !cloud);
  }

  // Your PayPal.Me link, e.g. "https://paypal.me/YourName". While empty, the coffee
  // note and the "Support RecovMe" link stay hidden.
  const DONATE_URL = "https://paypal.me/dhandenvert";
  function openDonate() {
    openSheet($("coffeeModal"), $("coffeeClose"), $("coffeeOpen"));
    $("coffeeOpen").onclick = () => openUrl(DONATE_URL);
  }

  let legalLoaded = false;
  async function openAbout() {
    openSheet($("aboutModal"), $("aboutClose"));
    $("aboutSource").onclick = () => openUrl("https://github.com/trevnedai/recovme");
    $("aboutVersion").textContent = $("versionText").textContent.replace(/^Version /, "RecovMe ");
    if (legalLoaded) return;
    try {
      const t = await call("legal_texts");
      if (t) {
        $("aboutNotice").textContent = t.notice;
        $("aboutLicense").textContent = t.license;
        legalLoaded = true;
      }
    } catch (_) {}
  }
  const openPhoneHelp = () => openSheet($("phoneModal"), $("phoneClose"));

  // ───────────────────────────────────────────────────────────── updates
  // A newer version is found through GitHub's latest release, then downloaded,
  // checked against RecovMe's signing key, installed, and the app restarts.
  const AUTO_UPDATE_KEY = "recovme.autoUpdate";
  // Windows: the results folder is closed to other programs while a scan runs.
  // If RecovMe is forced to quit, it can stay read-only; say so next time.
  const UNFINISHED_KEY = "recovme.unfinishedScan";
  function markUnfinished(dir) {
    try {
      if (dir) localStorage.setItem(UNFINISHED_KEY, dir);
      else localStorage.removeItem(UNFINISHED_KEY);
    } catch (_) {}
  }
  function tellIfUnfinished() {
    let dir = null;
    try {
      dir = localStorage.getItem(UNFINISHED_KEY);
    } catch (_) {}
    markUnfinished(null);
    if (dir && state.platform === "windows") {
      dialog(
        "The Last Scan Didn't Finish",
        `RecovMe was closed before the last scan ended, so its results folder may still be read-only. The files found so far are in “${dir}”. To move or delete them, Windows asks for an administrator's permission.`,
        "OK",
        true
      );
    }
  }
  const autoUpdateOn = () => {
    try { return localStorage.getItem(AUTO_UPDATE_KEY) !== "off"; } catch (_) { return true; }
  };
  let pendingUpdate = null;
  let putOff = false; // "Later" hides the bar; Settings still offers the update
  let installing = false;

  function showUpdateBar() {
    const offer = !!pendingUpdate && !putOff && !state.scanning && !installing;
    $("updateBar").classList.toggle("hidden", !offer && !installing);
    if (offer) $("updateText").textContent = `RecovMe ${pendingUpdate.version} is available. You have ${pendingUpdate.current}.`;
  }
  function showUpdateState(checked) {
    $("updateState").textContent = pendingUpdate
      ? `RecovMe ${pendingUpdate.version} is available (you have ${pendingUpdate.current}). Updating takes a minute, then RecovMe opens again.`
      : checked ? "You have the latest version of RecovMe." : $("versionText").textContent;
    $("btnUpdates").textContent = pendingUpdate ? "Update Now" : "Check Now";
  }

  async function checkUpdate(quiet) {
    try {
      pendingUpdate = await call("check_update");
    } catch (e) {
      if (!quiet) throw e;
      return;
    }
    showUpdateBar();
  }

  async function installUpdate() {
    if (state.scanning) return toast("A scan is running. Update when it has finished.");
    installing = true;
    const parts = ["updateLater", "updateNotes"];
    $("updateBar").classList.remove("hidden");
    $("updateNow").disabled = true;
    parts.forEach((id) => $(id).classList.add("hidden"));
    $("updateText").textContent = "Downloading the update…";
    try {
      await call("install_update");
    } catch (e) {
      installing = false;
      $("updateNow").disabled = false;
      parts.forEach((id) => $(id).classList.remove("hidden"));
      showUpdateBar();
      dialog("Couldn't Update", String(e), "OK", true);
    }
  }

  // ───────────────────────────────────────────────────────────── pointer and keys
  function bindTouch() {
    // Dots light up inside a tile round the pointer, and a drive leans towards it.
    let tile = null, box = null;
    const flat = (t) => t && ["--rx", "--ry"].forEach((k) => t.style.removeProperty(k));
    document.addEventListener("pointermove", (e) => {
      const t = e.target.closest?.(".tile, .card") || null;
      if (t !== tile) {
        flat(tile);
        tile = t;
        box = null;
      }
      if (!t) return;
      // Measured once for each tile: asking at every move makes the page lay itself out again.
      const r = (box = box || t.getBoundingClientRect());
      const x = e.clientX - r.left, y = e.clientY - r.top;
      t.style.setProperty("--mx", `${x.toFixed(0)}px`);
      t.style.setProperty("--my", `${y.toFixed(0)}px`);
      if (t.classList.contains("card") && !root.classList.contains("calm")) {
        t.style.setProperty("--ry", `${((x / r.width - 0.5) * 9).toFixed(1)}deg`);
        t.style.setProperty("--rx", `${((0.5 - y / r.height) * 7).toFixed(1)}deg`);
      }
    }, { passive: true });
    const again = () => (box = null);
    window.addEventListener("scroll", again, { capture: true, passive: true });
    window.addEventListener("resize", again);
    root.addEventListener("pointerleave", () => flat(tile));

    // The window is not a web page: no menu with Reload in it, except where text can be copied.
    document.addEventListener("contextmenu", (e) => {
      if (!e.target.closest("input, pre, .save-path")) e.preventDefault();
    });
    document.addEventListener("keydown", (e) => {
      const cmd = e.metaKey || e.ctrlKey;
      const key = e.key.toLowerCase();
      if (key === "f5" || (cmd && key === "r")) {
        // Reloading would lose sight of a running scan.
        e.preventDefault();
        if (state.view === "home" && !closeOpenModal) loadDrives();
      } else if (closeOpenModal) return;
      else if (cmd && key === "o") {
        e.preventDefault();
        if (state.view === "home") pickImage();
      } else if (cmd && key === ",") {
        e.preventDefault();
        openSettings();
      } else if (key === "escape" && state.view === "setup") goHome();
    });
  }

  async function pickImage() {
    if (state.scanning) return toast("A scan is running. Stop it first.");
    const d = await call("pick_image").catch((e) => toast(String(e)));
    if (!d) return;
    if (d.blocked) return dialog("Can't Read This Backup", d.blocked, "OK", true);
    if (isPhone(d) && !(await confirmExpectations(d.kind))) return;
    if (isPhone(d)) d.picked = true;
    openSetup(d);
  }

  // ───────────────────────────────────────────────────────────── start
  async function init() {
    document.querySelectorAll("i[data-icon]").forEach((el) => (el.innerHTML = ICON[el.dataset.icon] || ""));
    root.dataset.look = lookNow();
    try {
      dots = window.RecovDots.start($("dots"), () => PALETTE[lookNow()], store.get("pace", {}).level);
    } catch (_) {}
    applyMotion();
    bindOptions();
    bindShelf();
    bindSettings();
    bindTouch();
    DriveMap.bind();
    $("homeTitle").classList.add("forming");
    $("drives").innerHTML = '<p class="shelf-empty"><span class="dot3"><i></i><i></i><i></i></span>Looking for drives…</p>';
    show("home");
    appIcon.onload = () => state.view === "home" && drawStage();
    appIcon.src = "icon.png";
    applyLook();
    try {
      state.platform = await call("platform");
    } catch (_) {}
    document.body.classList.toggle("mac", state.platform === "macos");
    document.querySelectorAll(".mac-only").forEach((el) => el.classList.toggle("hidden", state.platform !== "macos"));
    document.querySelectorAll(".windows-only").forEach((el) => el.classList.toggle("hidden", state.platform !== "windows"));

    $("btnRefresh").onclick = () => loadDrives();
    $("btnPhoneHelp").onclick = openPhoneHelp;
    $("btnBack").onclick = goHome;
    $("btnPast").onclick = openPast;
    $("btnSettings").onclick = openSettings;
    $("btnTimeMachine").onclick = () => call("open_time_machine").catch((e) => toast(String(e)));
    $("btnPick").onclick = async () => {
      const p = await call("pick_folder");
      if (!p) return;
      state.output = p;
      showSavePath(p);
      validate();
    };
    $("btnStart").onclick = startScan;
    $("btnStop").onclick = async () => {
      const ok = await dialog("Stop the Scan?", "Everything found so far is kept and organized.", "Stop Scan", false, true);
      if (!ok || !state.scanning || $("btnStop").disabled) return;
      $("btnStop").disabled = true;
      $("btnStop").textContent = "Stopping…";
      call("stop_scan");
    };
    $("btnOpen").onclick = () => state.sessionDir && openPath(state.sessionDir);
    $("btnAgain").onclick = () => {
      goHome();
      loadDrives();
    };
    $("btnCoffee").onclick = () => openUrl(DONATE_URL);
    Family.bind();
    $("updateNow").onclick = installUpdate;
    $("updateNotes").onclick = () => openUrl("https://github.com/trevnedai/recovme/blob/main/CHANGELOG.md");
    $("updateLater").onclick = () => {
      putOff = true;
      showUpdateBar();
    };

    // The dots gather, then make the page. Drives that answer later are made when they come.
    const drives = loadDrives();
    await Promise.race([drives, wait(450)]);
    await Promise.race([document.fonts ? document.fonts.ready : null, wait(300)]);
    launching = false;
    formUp([$("homeTitle"), ...$("drives").querySelectorAll(".card")], 950);
    rememberPace();

    try {
      const eng = await call("engine_status");
      const missing = [];
      if (!eng.photorec) missing.push("deep scan");
      if (!eng.tskRecover) missing.push("quick scan");
      if (missing.length) {
        $("engineBadge").textContent = `Engine missing: ${missing.join(", ")}`;
        toast(`A part of RecovMe is missing: ${missing.join(", ")}. Please install RecovMe again from recovme.app.`);
      }
    } catch (_) {}
    try {
      state.output = await call("default_output_dir");
    } catch (_) {}
    showSavePath(state.output);
    try {
      $("versionText").textContent = `Version ${DEMO ? Demo.version : await T.app.getVersion()}`;
    } catch (_) {}
    if (DEMO) Demo.listen(onEvent);
    else {
      await T.event.listen("scan-event", (e) => onEvent(e.payload));
      await T.event.listen("app-closing", () => {
        // The scan is stopped and tidied up before RecovMe quits.
        markUnfinished(null);
        $("btnStop").disabled = true;
        $("btnStop").textContent = "Stopping…";
        toast("Stopping the scan and saving what was found. RecovMe will close by itself.");
      });
      await T.event.listen("update-progress", (e) => {
        const [got, total] = e.payload;
        $("updateText").textContent = total && got >= total
          ? "Installing the update. RecovMe will open again by itself."
          : total ? `Downloading the update… ${Math.floor((got / total) * 100)}%` : `Downloading the update… ${fmtBytes(got)}`;
      });
    }
    if (autoUpdateOn()) setTimeout(() => checkUpdate(true), 2500);
    tellIfUnfinished();
    window.addEventListener("focus", () => lookAgain(true));
    setInterval(() => lookAgain(false), 5000);
    if (DEMO) {
      await drives;
      await Demo.autoplay({ pick: selectDrive, mode: (m) => markMode((state.mode = m)), start: startScan });
    }
  }

  init();
})();
