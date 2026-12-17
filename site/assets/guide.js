// Guide pages: point the download buttons straight at the newest installers.
// On any error they keep linking to the GitHub releases page, and so does an
// installer address that isn't on RecovMe's own GitHub releases.
(() => {
  const mac = document.querySelector("[data-dl=mac]");
  const win = document.querySelector("[data-dl=win]");
  if (!mac || !win) return;
  if (/Windows/i.test(navigator.userAgent || "")) {
    mac.classList.replace("btn-amber", "btn-ghost");
    win.classList.replace("btn-ghost", "btn-amber");
    win.parentNode.insertBefore(win, mac);
  }
  const DOWNLOADS = "https://github.com/trevnedai/recovme/releases/download/";
  const official = (asset) => {
    const u = asset && asset.browser_download_url;
    return typeof u === "string" && u.startsWith(DOWNLOADS) ? u : null;
  };
  fetch("https://api.github.com/repos/trevnedai/recovme/releases/latest", { headers: { Accept: "application/vnd.github+json" } })
    .then((r) => (r.ok ? r.json() : Promise.reject(r.status)))
    .then((rel) => {
      const find = (re) => (rel.assets || []).find((a) => re.test(a.name));
      const dmg = official(find(/\.dmg$/i));
      const exe = official(find(/setup\.exe$/i) || find(/\.exe$/i));
      if (dmg) mac.href = dmg;
      if (exe) win.href = exe;
    })
    .catch(() => {});
})();
