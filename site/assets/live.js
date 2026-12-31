// RecovMe — Copyright © 2026 Dhan Denvert Asuncion
// SPDX-License-Identifier: GPL-3.0-or-later (with additional terms: see NOTICE.md)
// What moves on the home page. dots.js and icons.js are the app's own files (src/), copied.
// Without this script the page reads the same, standing still. Nothing here goes online.
(() => {
  "use strict";
  const $ = (id) => document.getElementById(id);
  const all = (q, el = document) => [...el.querySelectorAll(q)];
  const root = document.documentElement, still = matchMedia("(prefers-reduced-motion: reduce)");
  const calm = () => still.matches;
  const clamp = (v) => Math.min(1, Math.max(0, v));
  const Icons = window.RecovIcons || {};
  for (const el of all("[data-ico]")) el.innerHTML = Icons[el.dataset.ico] || "";
  if (!calm()) root.classList.add("live");

  // ── the living dots behind the page ──
  const rgb = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16) / 255);
  const P = { dark: true, strength: 0.34 };
  for (const [k, v] of Object.entries({ rest: "#2c665b", bright: "#fffaeb", teal: "#3cc4ab", tealDim: "#1b6558", cream: "#f3efe2", coral: "#f07f5a", amber: "#f9a62b", quiet: "#25554c", photos: "#f07f5a", videos: "#f9a62b", audio: "#ffd98a", documents: "#f6ecd2", archives: "#7fe0cf" })) P[k] = rgb(v);
  const dots = window.RecovDots && window.RecovDots.start($("dots"), () => P, 0);
  if (dots && calm()) dots.setCalm(true);

  /** A shape is made of dots while its place is on the screen, and let go when it leaves. */
  const place = (name, el, make, o) => {
    if (!dots) return { again() {} };
    let here = false;
    const show = () => here && dots.show(name, el, make, o);
    new IntersectionObserver((list) => {
      const e = list.at(-1);
      if (e.isIntersecting === here) return;
      here = e.isIntersecting;
      if (here) show(); else dots.drop(name);
    }, { rootMargin: "60px" }).observe(el);
    return { again: show };
  };

  // The opening: the arrow of the icon comes round while the files fly home.
  let round = calm() ? 1 : 0;
  const arrow = place("hero", $("home-art"), (w, h, p) => window.RecovDots.Shapes.arrow(Math.min(w, h) * 1.12, round, p), { tilt: true, keep: true });
  if (!calm()) {
    const t0 = performance.now();
    const turn = setInterval(() => {
      round = clamp((performance.now() - t0 - 300) / 1700);
      arrow.again();
      if (round >= 1) clearInterval(turn);
    }, 70);
  }
  /** Things with depth lean towards the pointer. */
  const lean = (area, el, deg) => {
    if (calm() || !matchMedia("(hover: hover)").matches) return;
    area.addEventListener("pointermove", (e) => {
      const r = area.getBoundingClientRect();
      el.style.transform = `rotateY(${((e.clientX - r.left) / r.width - 0.5) * deg}deg) rotateX(${(0.5 - (e.clientY - r.top) / r.height) * deg}deg)`;
    }, { passive: true });
    area.addEventListener("pointerleave", () => { el.style.transform = ""; });
  };
  lean($("home-art"), $("pile"), 26);

  // ── buttons: the colour grows from where the pointer came in, and dots fly when pressed ──
  for (const b of all(".btn")) {
    b.addEventListener("pointerenter", (e) => {
      const r = b.getBoundingClientRect();
      b.style.setProperty("--bx", `${e.clientX - r.left}px`);
      b.style.setProperty("--by", `${e.clientY - r.top}px`);
    });
    b.addEventListener("pointerdown", (e) => dots && dots.burst(e.clientX, e.clientY, "amber", 1));
  }
  // The second pair of download buttons goes where the first pair goes (home.js finds the files).
  const follow = () => { for (const a of all("[data-dl]")) a.href = $("dl-" + a.dataset.dl).href || a.href; };
  new MutationObserver(follow).observe($("dl-mac").parentNode, { attributes: true, subtree: true, attributeFilter: ["href"] });

  // ── coming into view ──
  const seen = new IntersectionObserver((list) => {
    let n = 0;
    for (const e of list) if (e.isIntersecting) {
      e.target.style.setProperty("--w", `${Math.min(n++, 4) * 0.08}s`);
      e.target.classList.add("in");
      seen.unobserve(e.target);
    }
  }, { threshold: 0.12 });
  all(".rv").forEach((el) => seen.observe(el));
  // What isn't on the screen doesn't move.
  const rest = new IntersectionObserver((list) => list.forEach((e) => e.target.classList.toggle("away", !e.isIntersecting)));
  [$("home-art"), $("stage"), ...all(".ticker")].forEach((el) => rest.observe(el));

  // ── reading: the map under the bar, the menu, and the three screens ──
  const how = $("how"), shots = all("img", $("screens")), steps = all("li", $("stepper")), fills = all(".bar b", $("stepper"));
  const links = all('.top nav a[href^="#"]'), parts = links.map((a) => document.querySelector(a.getAttribute("href")));
  let step = 0;
  const setStep = (n) => {
    if (n === step) return;
    step = n;
    shots.forEach((s, i) => { s.classList.toggle("on", i === n); s.classList.toggle("past", i < n); });
    steps.forEach((s, i) => { s.classList.toggle("on", i === n); s.firstElementChild.setAttribute("aria-current", i === n ? "step" : "false"); });
  };
  const roomy = () => root.classList.contains("live");
  let due = 0;
  const read = () => {
    due = 0;
    const H = innerHeight, max = root.scrollHeight - H;
    $("readlit").setAttribute("width", `${clamp(scrollY / max) * 100}%`);
    if (roomy()) {
      const r = how.getBoundingClientRect(), k = clamp(-r.top / (r.height - H)) * 3, n = Math.min(2, Math.floor(k));
      setStep(n);
      fills.forEach((f, i) => { f.style.transform = `translateX(${(clamp(k - i) - 1) * 100}%)`; });
    }
    let on = -1;
    parts.forEach((p, i) => { if (p.getBoundingClientRect().top < H * 0.45) on = i; });
    links.forEach((a, i) => a.classList.toggle("on", i === on));
  };
  const queue = () => { if (!due) due = requestAnimationFrame(read); };
  addEventListener("scroll", queue, { passive: true });
  addEventListener("resize", queue);
  read();
  steps.forEach((s, i) => s.firstElementChild.addEventListener("click", () => {
    if (!roomy()) return setStep(i);
    const r = how.getBoundingClientRect();
    scrollTo({ top: scrollY + r.top + ((i + 0.12) / 3) * (r.height - innerHeight), behavior: "smooth" });
  }));

  // ── run a scan yourself ──
  const KINDS = "photos photos videos photos documents photos audio photos documents photos videos photos archives photos documents photos photos videos photos documents audio photos photos documents photos videos photos photos".split(" ");
  const SOURCES = {
    card: { share: 1, low: false, head: "Good Chance", text: "Memory cards keep deleted files until something new is saved over them." },
    drive: { share: 0.85, low: false, head: "Good Chance", text: "Hard drives leave deleted files in place until the space is used again." },
    ssd: { share: 0.08, low: true, head: "Low Chance", text: "Laptop SSDs wipe deleted files on their own, often within minutes. RecovMe tells you before you start." },
  };
  const space = $("space"), stage = $("stage"), go = $("lab-go"), kindButtons = all("[data-kind]"), srcButtons = all("[data-src]");
  let photo = 0;
  const files = KINDS.map((kind, i) => {
    const el = document.createElement("span"), a = i * 2.39996, r = 0.2 + ((i * 37) % 100) / 125;
    el.className = "file";
    const set = { "--l": `${50 + Math.cos(a) * Math.sqrt(r) * 50}%`, "--tp": `${51 + Math.sin(a) * Math.sqrt(r) * 48}%`, "--z": `${-170 + ((i * 53) % 9) * 32}px`, "--rx": `${Math.cos(a * 1.7) * 24}deg`, "--ry": `${Math.sin(a * 1.3) * 38}deg`, "--s": `${4 + (i % 5)}s`, "--dl": `${-(i % 7)}s` };
    for (const [k, v] of Object.entries(set)) el.style.setProperty(k, v);
    el.innerHTML = kind === "photos" ? `<em class="pic" style="--i:${photo++ % 16}"></em>` : `<em>${Icons["pic-" + kind] || ""}</em>`;
    space.append(el);
    return { el, kind, home: [set["--l"], set["--tp"]] };
  });
  lean(stage, space, 14);
  let source = "card", timer = 0, running = false;
  const picked = () => new Set(kindButtons.filter((b) => b.getAttribute("aria-pressed") === "true").map((b) => b.dataset.kind));
  const wanted = (f, set) => set.has("everything") || set.has(f.kind);
  const bar = (k) => { $("lab-bar").style.transform = `translateX(${(k - 1) * 100}%)`; };
  const label = (t) => { $("lab-label").textContent = t; };
  const clear = () => {
    clearInterval(timer);
    running = false;
    stage.classList.remove("scanning");
    const set = picked();
    for (const f of files) {
      f.el.classList.remove("back");
      f.el.classList.toggle("no", !wanted(f, set));
      f.el.style.setProperty("--l", f.home[0]);
      f.el.style.setProperty("--tp", f.home[1]);
    }
    $("lab-n").textContent = "0";
    $("lab-say").textContent = `files found, of ${files.length} sample files`;
    $("lab-note").textContent = set.size ? "RecovMe only reads the drive. It never writes to it." : "Choose at least one kind of file.";
    go.disabled = !set.size;
    label("Start Scan");
    bar(0);
  };
  const scan = () => {
    clear();
    const set = picked(), can = files.filter((f) => wanted(f, set)), low = SOURCES[source].low;
    const back = can.slice(0, Math.max(1, Math.round(can.length * SOURCES[source].share)));
    // In the end they stand sorted by kind, as in the app.
    const order = [...back].sort((a, b) => KINDS.indexOf(a.kind) - KINDS.indexOf(b.kind));
    let n = 0, t = 0;
    const land = (f, slot) => {
      f.el.style.setProperty("--l", `${7.4 + (slot % 7) * 14.2}%`);
      f.el.style.setProperty("--tp", `${15 + Math.floor(slot / 7) * 23.5}%`);
      f.el.classList.add("back");
    };
    const end = (stopped) => {
      clearInterval(timer);
      running = false;
      stage.classList.remove("scanning");
      if (!stopped) order.forEach(land);
      bar(1);
      label("Scan Again");
      $("lab-say").textContent = n === 1 ? "file came back" : stopped ? "files kept, stopped early" : "files came back, sorted by kind";
      $("lab-note").textContent = stopped ? "Stopping keeps everything found so far." : low ? "The rest was already wiped by the SSD itself. Look in your backups first." : "Every one of them is yours to save, free.";
      if (dots && !calm()) { const r = stage.getBoundingClientRect(); dots.burst(r.left + 60, r.bottom - 70, "amber", 1.3); }
    };
    scan.stop = () => end(true);
    if (calm()) { n = back.length; $("lab-n").textContent = n; return end(false); }
    running = true;
    stage.classList.add("scanning");
    label("Stop");
    $("lab-note").textContent = "Quick Scan: looking for files that still have their names.";
    const total = back.length + 7;
    timer = setInterval(() => {
      t++;
      bar(t / total);
      if (t > 3 && n < back.length) { land(back[n], n); $("lab-n").textContent = ++n; }
      if (t === Math.round(total * 0.35)) $("lab-note").textContent = "Deep Scan: reading every block for the rest.";
      if (t === total - 2) $("lab-note").textContent = "Organize: sorting what came back.";
      if (t >= total) end(false);
    }, low ? 300 : 170);
  };
  go.addEventListener("click", () => (running ? scan.stop() : scan()));
  for (const b of kindButtons) b.addEventListener("click", () => {
    const on = b.getAttribute("aria-pressed") !== "true", every = b.dataset.kind === "everything";
    for (const o of kindButtons) if (on && (o.dataset.kind === "everything") !== every) o.setAttribute("aria-pressed", "false");
    b.setAttribute("aria-pressed", String(on));
    clear();
  });
  const choose = (b, focus) => {
    source = b.dataset.src;
    for (const o of srcButtons) { o.setAttribute("aria-checked", String(o === b)); o.tabIndex = o === b ? 0 : -1; }
    if (focus) b.focus();
    const s = SOURCES[source], box = $("lab-chance");
    box.classList.toggle("low", s.low);
    box.firstElementChild.textContent = s.head;
    box.lastElementChild.textContent = s.text;
    clear();
  };
  srcButtons.forEach((b, i) => {
    b.addEventListener("click", () => choose(b));
    b.addEventListener("keydown", (e) => {
      const d = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
      if (!d) return;
      e.preventDefault();
      choose(srcButtons[(i + d + srcButtons.length) % srcButtons.length], true);
    });
  });
  clear();
  // The first scan starts by itself, once, when the stage is well in view and nobody touched it.
  let touched = false;
  $("lab").addEventListener("pointerdown", () => { touched = true; });
  $("lab").addEventListener("keydown", () => { touched = true; });
  if (!calm()) {
    const first = new IntersectionObserver(([e]) => {
      if (!e.isIntersecting) return;
      first.disconnect();
      setTimeout(() => { if (!touched) scan(); }, 1400);
    }, { threshold: 0.65 });
    first.observe(stage);
  }

  // ── the features show themselves while they are on the screen ──
  const SIGNS = "abcdef0123456789_~";
  const shows = {
    names(el) {
      const rows = all("li", el).map((li) => ({ li, b: li.querySelector("b") }));
      for (const r of rows) r.from = r.b.textContent;
      let alive = 0;
      const turn = (r, me, wait) => setTimeout(() => {
        let k = 0;
        const to = r.b.dataset.to, tick = setInterval(() => {
          if (me !== alive) return clearInterval(tick);
          k++;
          r.b.textContent = [...to].map((c, i) => (i < k ? c : SIGNS[(i * 7 + k * 5) % SIGNS.length])).slice(0, Math.max(k, r.from.length)).join("");
          if (k >= to.length) { clearInterval(tick); r.li.classList.add("ok"); }
        }, 38);
      }, wait);
      const play = () => {
        const me = ++alive;
        rows.forEach((r, i) => { r.b.textContent = r.from; r.li.classList.remove("ok"); turn(r, me, 700 + i * 650); });
      };
      return { play, every: 8000, stop: () => alive++, last: () => rows.forEach((r) => { r.b.textContent = r.b.dataset.to; r.li.classList.add("ok"); }) };
    },
    opens(el) {
      const n = el.querySelector("strong"), b = el.querySelector(".bar b");
      const last = () => { n.textContent = "95%"; b.style.transform = "translateX(-5%)"; };
      return { last, play() {
        const t0 = performance.now();
        b.style.transform = "translateX(-5%)";
        const f = (t) => { const k = clamp((t - t0) / 1600); n.textContent = `${Math.round(95 * (1 - (1 - k) ** 3))}%`; if (k < 1) requestAnimationFrame(f); };
        requestAnimationFrame(f);
      } };
    },
    engines(el) { return { last: () => el.classList.add("run"), every: 3400, play: () => el.classList.toggle("run") }; },
    sorter(el) {
      const cols = all("div", el).map((d) => ({ d, k: d.dataset.k, fold: d.querySelector(".fold"), n: d.querySelector("b") }));
      const flow = [0, 0, 3, 0, 1, 0, 2, 0, 4, 3, 0, 1], counts = [0, 0, 0, 0, 0];
      let at = 0;
      return { every: 620, last: () => cols.forEach((c, i) => { c.n.textContent = [6, 2, 1, 2, 1][i]; }), play() {
        if (at && at % 48 === 0) { counts.fill(0); cols.forEach((c) => { c.n.textContent = 0; }); }
        const i = flow[at++ % flow.length], c = cols[i], f = document.createElement("i");
        f.className = "fly";
        f.innerHTML = Icons["pic-" + c.k] || "";
        c.d.append(f);
        f.animate([{ transform: `translate(${(((at * 47) % 9) - 4) * 34}px, -190px) rotate(${(at % 2 ? 1 : -1) * 60}deg) scale(.6)`, opacity: 0 }, { opacity: 1, offset: 0.25 }, { transform: "translate(0, 34px) scale(.9)", opacity: 1 }], { duration: 950, easing: "cubic-bezier(.5,0,.7,1)" }).onfinish = () => {
          f.remove();
          c.n.textContent = ++counts[i];
          c.fold.classList.add("bump");
          setTimeout(() => c.fold.classList.remove("bump"), 160);
        };
      } };
    },
  };
  for (const el of all("[data-run]")) {
    const s = shows[el.id || "engines"](el);
    if (calm()) { s.last(); continue; }
    let clock = 0, done = false;
    new IntersectionObserver((list) => {
      const e = list.at(-1);
      clearInterval(clock);
      if (s.stop) s.stop();
      if (!e.isIntersecting || (done && !s.every)) return;
      done = true;
      s.play();
      if (s.every) clock = setInterval(() => document.hidden || s.play(), s.every);
    }, { threshold: 0.4 }).observe(el);
  }

  // ── the drive you picked, in dots; what may still be on it is lit ──
  const box = (c, r, q) => (i, j) => {
    const x = Math.max(q - i, i - (c - 1 - q), 0), y = Math.max(q - j, j - (r - 1 - q), 0);
    return i >= 0 && j >= 0 && i < c && j < r && x * x + y * y <= (q + 0.35) ** 2;
  };
  const inBox = (i, j, a, b, c, d) => i >= a && i <= c && j >= b && j <= d;
  const EXTERNAL = { size: [38, 25], body: box(38, 25, 4), part: (i, j) => (inBox(i, j, 32, 18, 33, 19) ? 2 : inBox(i, j, 4, 4, 28, 20) ? 1 : 0) };
  const DRIVES = {
    sd: { size: [26, 32], body: (i, j) => box(26, 32, 2)(i, j) && i - j <= 18, part: (i, j) => (inBox(i, j, 4, 3, 19, 7) ? ((i - 4) % 4 < 2 ? 2 : 0) : inBox(i, j, 3, 11, 22, 28) ? 1 : 0) },
    usb: { size: [18, 36], body: (i, j) => (j < 9 ? inBox(i, j, 3, 0, 14, 9) : box(18, 45, 4)(i, j + 9)), part: (i, j) => (inBox(i, j, 6, 3, 7, 5) || inBox(i, j, 10, 3, 11, 5) ? 2 : inBox(i, j, 3, 12, 14, 31) ? 1 : 0) },
    hdd: EXTERNAL, essd: { size: [30, 20], body: box(30, 20, 5), part: (i, j) => (inBox(i, j, 4, 4, 25, 15) ? 1 : 0) },
    pchdd: { size: [30, 36], body: box(30, 36, 3), part: (i, j) => { const d = Math.hypot(i - 14.5, j - 14.5); return d < 1.7 || (j >= 17 && j <= 30 && Math.abs(i - 16 - ((j - 17) / 13) * 7.5) < 0.9) ? 2 : d > 3 && d < 11.4 ? 1 : 0; } },
    pcssd: { size: [44, 16], body: box(44, 16, 1), part: (i, j) => (inBox(i, j, 2, 2, 3, 13) ? (j % 2 ? 2 : 0) : inBox(i, j, 8, 3, 20, 12) || inBox(i, j, 25, 3, 37, 12) ? 1 : 0) },
    mac: { size: [44, 29], body: (i, j) => (j < 24 ? box(34, 24, 2)(i - 5, j) : inBox(i, j, 0, 24, 43, 28)), part: (i, j) => (j === 26 && i > 17 && i < 26 ? 2 : inBox(i, j, 8, 3, 35, 20) ? 1 : 0) },
  };
  const KIND = ["photos", "photos", "photos", "videos", "videos", "documents", "documents", "audio", "archives"];
  const LIT = { high: 0.82, mid: 0.42, low: 0.08, stop: 0 };
  const form = $("checker"), verdict = $("verdict");
  const drive = place("drive", $("drive-art"), (w, h, p) => {
    const D = DRIVES[form.querySelector('[name="dev"]:checked').value], [c, r] = D.size, g = Math.min(w / c, h / r, 13), out = [], share = LIT[verdict.dataset.level];
    let s = 31, run = 0, now = "photos", lit = false;
    const next = () => (s = (Math.imul(s, 1664525) + 1013904223) >>> 0) / 4294967296;
    for (let j = 0; j < r; j++) for (let i = 0; i < c; i++) {
      if (!D.body(i, j)) continue;
      const x = (i - (c - 1) / 2) * g, y = (j - (r - 1) / 2) * g, part = D.part(i, j);
      if (!D.body(i - 1, j) || !D.body(i + 1, j) || !D.body(i, j - 1) || !D.body(i, j + 1)) out.push(x, y, 9, ...p.teal, g * 0.4, x, y, -15, ...p.tealDim, g * 0.3);
      else if (part === 2) out.push(x, y, 13, ...p.cream, g * 0.4);
      else if (part === 1) {
        if (run-- <= 0) { run = 2 + Math.floor(next() * 6); now = KIND[Math.floor(next() * KIND.length)]; lit = next() < share; }
        out.push(x, y, lit ? 6 : -2, ...(lit ? p[now] : p.quiet), g * (lit ? 0.41 : 0.24));
      }
    }
    return { n: out.length / 7, d: Float32Array.from(out) };
  }, { tilt: true });
  form.addEventListener("change", () => {
    drive.again();
    verdict.classList.remove("new");
    void verdict.offsetWidth;
    verdict.classList.add("new");
  });

  // ── what RecovMe never does: every switch slides home again ──
  const NO = ["No. Saving is free, always.", "No. Your files never leave your computer.", "No. There is no tracking and there are no ads.", "No. There is no account to make."];
  all(".switch").forEach((b, i) => {
    b.addEventListener("click", () => {
      b.classList.remove("try");
      void b.offsetWidth;
      b.classList.add("try");
      const row = b.closest("li");
      row.classList.add("said");
      row.querySelector("small").textContent = NO[i];
    });
    b.addEventListener("animationend", () => b.classList.remove("try"));
  });

  // ── the family's dotted trail, as at the end of a scan in the app ──
  {
    const X = [62, 182, 302], TOP = 38, LOW = 190, R = (LOW - TOP) / 2, FROM = 6, END = 112, ROW = X[2] - FROM, BEND = Math.PI * R, TO = ROW + BEND + X[2] - END, rows = [];
    const at = (d) => { if (d <= ROW) return [FROM + d, TOP + 5 * Math.sin(d / 28)]; if (d <= ROW + BEND) { const t = (d - ROW) / R; return [X[2] + R * Math.sin(t), TOP + R - R * Math.cos(t)]; } return [X[2] - (d - ROW - BEND), LOW]; };
    for (let d = 0; d <= TO; d += 11.5) rows.push([d, ...at(d), 1.4 + 2.7 * (d / TO)]);
    for (let k = 1; k <= 2; k++) rows.push([TO, END - 8 + k * 8, LOW - k * 8, 4.1], [TO, END - 8 + k * 8, LOW + k * 8, 4.1]);
    rows.push([TO, END - 8, LOW, 4.4]);
    const mix = (t) => `rgb(${[[240, 249], [127, 166], [90, 43]].map(([a, b]) => Math.round(a + (b - a) * t)).join(" ")})`;
    $("family").querySelector("svg").innerHTML = rows.map(([d, x, y, r]) => `<circle cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="${r.toFixed(1)}" style="--c:${mix(d / TO)};--at:${Math.round(d * 1.6)}ms"/>`).join("");
  }
})();
