// RecovMe — Copyright © 2026 Dhan Denvert Asuncion
// SPDX-License-Identifier: GPL-3.0-or-later (with additional terms: see NOTICE.md)
// Home page in every language: the download buttons and the chance checker.
// The words come from the page itself, from <script type="application/json"
// id="home-text">, so a translated home page (built from site/index.html with
// site-src/home.<lang>.json) only changes that block. ${name}, ${ver} and
// ${what} in those words are filled in here.
(() => {
  const T = JSON.parse(document.getElementById("home-text").textContent);
  const fill = (text, key, value) => text.split("${" + key + "}").join(value);

  // Highlight the download that matches this computer.
  const ua = navigator.userAgent || "";
  const mac = document.getElementById("dl-mac"), win = document.getElementById("dl-win");
  if (/Windows/i.test(ua)) {
    mac.classList.replace("btn-amber", "btn-ghost");
    win.classList.replace("btn-ghost", "btn-amber");
    win.parentNode.insertBefore(win, mac);
  }

  // Point the buttons straight at the newest installers. If nothing has been
  // released yet, say so instead of sending people to an empty page. On any
  // other error the buttons keep linking to the releases page, and so does an
  // installer address that isn't on RecovMe's own GitHub releases.
  const RELEASES = "https://github.com/trevnedai/recovme/releases/latest";
  const DOWNLOADS = "https://github.com/trevnedai/recovme/releases/download/";
  const official = (asset) => {
    const u = asset.browser_download_url;
    return typeof u === "string" && u.startsWith(DOWNLOADS) ? u : RELEASES;
  };
  const label = (btn, text) => { btn.lastChild.textContent = " " + text; };
  const soon = (btn, name) => {
    btn.removeAttribute("href");
    btn.setAttribute("aria-disabled", "true");
    label(btn, fill(T.soon, "name", name));
  };
  fetch("https://api.github.com/repos/trevnedai/recovme/releases/latest", { headers: { Accept: "application/vnd.github+json" } })
    .then((r) => (r.status === 404 ? null : r.ok ? r.json() : Promise.reject(r.status)))
    .then((rel) => {
      if (!rel) {
        soon(mac, "Mac");
        soon(win, "Windows");
        return;
      }
      const find = (re) => (rel.assets || []).find((a) => re.test(a.name));
      const dmg = find(/\.dmg$/i);
      const exe = find(/setup\.exe$/i) || find(/\.exe$/i);
      if (dmg) mac.href = official(dmg); else soon(mac, "Mac");
      if (exe) win.href = official(exe); else soon(win, "Windows");
      const ver = (rel.tag_name || "").replace(/^v/, "");
      const req = document.querySelector(".req");
      if (ver && req) req.textContent = fill(T.version, "ver", ver) + req.textContent;
    })
    .catch(() => {});

  // Honest chance checker. Each verdict is [why, what to do] in T.verdicts.
  const say = (level, [why, todo]) => ({ level, label: T.levels[level], why, todo });
  const V = {
    good: (key) => say("high", T.verdicts[key]),
    mid: (key) => say("mid", T.verdicts[key]),
    low: (key) => say("low", T.verdicts[key]),
    stop: (key) => say("stop", T.verdicts[key]),
  };
  const STOP = V.stop("dead");
  const named = (key, what) => say("high", T.verdicts[key].map((text) => fill(text, "what", T.what[what])));
  const FORMAT_OK = (what) => named("formatOk", what);
  const RAW_OK = (what) => named("rawOk", what);
  const table = {
    sd: { del: V.good("sd.del"), fmt: FORMAT_OK("card"), raw: RAW_OK("card") },
    usb: { del: V.good("usb.del"), fmt: FORMAT_OK("stick"), raw: RAW_OK("stick") },
    hdd: { del: V.good("hdd.del"), fmt: FORMAT_OK("drive"), raw: RAW_OK("drive") },
    pchdd: { del: V.good("pchdd.del"), fmt: FORMAT_OK("drive"), raw: RAW_OK("drive") },
    essd: { del: V.mid("essd.del"), fmt: V.mid("essd.fmt"), raw: RAW_OK("ssd") },
    pcssd: { del: V.low("pcssd.del"), fmt: V.low("pcssd.fmt"), raw: V.mid("pcssd.raw") },
    mac: { del: V.low("mac.del"), fmt: V.stop("mac.fmt"), raw: V.low("mac.raw") },
  };

  const level = document.getElementById("v-level"), why = document.getElementById("v-why"), todo = document.getElementById("v-todo");
  const box = document.getElementById("verdict");
  const form = document.getElementById("checker");
  function update() {
    const dev = form.querySelector('input[name="dev"]:checked').value;
    const what = form.querySelector('input[name="what"]:checked').value;
    const v = what === "dead" ? STOP : table[dev][what];
    box.dataset.level = v.level;
    level.textContent = v.label;
    why.textContent = v.why;
    todo.textContent = v.todo;
  }
  form.addEventListener("change", update);
  form.addEventListener("submit", (e) => e.preventDefault());
  update();
})();
