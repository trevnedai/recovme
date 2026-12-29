// RecovMe — Copyright © 2026 Dhan Denvert Asuncion
// SPDX-License-Identifier: GPL-3.0-or-later (with additional terms: see NOTICE.md)
// RecovMe's own icons, on a 24 by 24 sheet. Every one has a piece missing, and three
// growing dots (the trail of RecovMe's app icon) are bringing it back. The lines carry
// pathLength="1", so an icon can draw itself again when it is touched (styles.css, ".ri").
(() => {
  "use strict";
  const line = (d) => `<path pathLength="1" d="${d}"/>`;
  const ring = (x, y, r) => `<circle pathLength="1" cx="${x}" cy="${y}" r="${r}"/>`;
  const dots = (list) => list.map(([x, y, r]) => `<circle cx="${x}" cy="${y}" r="${r}"/>`).join("");
  const icon = (lines, trail = []) =>
    `<svg class="ri" viewBox="0 0 24 24" aria-hidden="true" focusable="false"><g class="ri-l">${lines.join("")}</g>` +
    (trail.length ? `<g class="ri-t">${dots(trail)}</g>` : "") + "</svg>";

  // The missing corner, bottom right, of the shapes that share one outline.
  const PAGE = "M12.5 20.75H7a1.5 1.5 0 0 1-1.5-1.5V4.75A1.5 1.5 0 0 1 7 3.25h6.75L18.5 8v4.75";
  const FOLD = "M13.75 3.25V8h4.75";
  const PAGE_T = [[18.5, 15.5, 0.75], [18, 18.15, 1], [15.75, 20.2, 1.3]];
  const PHONE = "M12.25 20.75H8.5a2 2 0 0 1-2-2V5.25a2 2 0 0 1 2-2h7a2 2 0 0 1 2 2v7.5";
  const PHONE_T = [[17.5, 15.5, 0.75], [17.1, 18.1, 1], [15, 20.1, 1.3]];
  const FRAME = "M13.5 19.25H5.75a2 2 0 0 1-2-2V6.75a2 2 0 0 1 2-2h12.5a2 2 0 0 1 2 2v4.75";
  const FRAME_T = [[20.25, 14.2, 0.75], [19.7, 16.8, 1], [17.1, 18.75, 1.3]];

  // Small pictures of files, drawn for RecovMe like the cards in its app icon.
  const at = (x, y, turn, body) => `<g transform="translate(${x} ${y}) rotate(${turn})">${body}</g>`;
  const fill = (color, d) => `<path fill="${color}" d="${d}"/>`;
  const PAPER = "#fbf3e2", CORAL = "#f2694a", AMBER = "#faa62b";
  const HILLS = fill("#ffcf93", "M3 3h42v32H3Z") + `<circle cx="34" cy="11.5" r="4.6" fill="${CORAL}"/>`
    + fill("#3e9c86", "M3 26 14 14.5l10 10.5 6-5.5L45 32v3H3Z") + fill("#1f6457", "M3 31c9-6 17-5 25-1.5S41 32 45 29.5V35H3Z");
  const PHOTO = `<rect width="48" height="38" rx="4" fill="${PAPER}"/>${HILLS}`;
  const PAPER_PAGE = fill(PAPER, "M4 0h19l11 11v27a4 4 0 0 1-4 4H4a4 4 0 0 1-4-4V4a4 4 0 0 1 4-4Z") + fill("#d8cbb1", "M23 0v8a3 3 0 0 0 3 3h8Z")
    + fill(CORAL, "M7 15h13v3.2H7Z") + fill("#b8ac94", "M7 22.5h20v2.6H7ZM7 28.5h20v2.6H7ZM7 34.5h12v2.6H7Z");
  const SONG = `<rect width="40" height="40" rx="9" fill="${CORAL}"/><path fill="none" stroke="${PAPER}" stroke-width="2.8" stroke-linejoin="round" d="M15.4 28V13.2l13.6-3V25"/>`
    + `<circle cx="12" cy="28.2" r="3.9" fill="${PAPER}"/><circle cx="25.6" cy="25.2" r="3.9" fill="${PAPER}"/>`;
  const FILM = `<rect width="46" height="36" rx="7" fill="${AMBER}"/><path fill="#0c211d" stroke="#0c211d" stroke-width="2.5" stroke-linejoin="round" d="M19 12v12l10-6Z"/>`;
  const ZIP = `<rect width="36" height="42" rx="7" fill="#3e9c86"/>` + fill("#1f6457", "M13 0h10v24H13Z")
    + fill(PAPER, "M13 3h5v3h-5ZM18 7h5v3h-5ZM13 11h5v3h-5ZM18 15h5v3h-5Z") + `<rect x="13" y="20" width="10" height="13" rx="3" fill="${PAPER}"/><rect x="16.2" y="26" width="3.6" height="4" rx="1" fill="#1f6457"/>`;
  const small = (w, h, body) => `<svg class="kind-pic" viewBox="0 0 ${w} ${h}" aria-hidden="true" focusable="false">${body}</svg>`;
  const mini = (x, y, turn, body) => at(x, y, turn, `<g transform="scale(0.86)">${body}</g>`);
  const picture = (body) => `<svg class="pic" viewBox="0 0 168 58" aria-hidden="true" focusable="false">${body}</svg>`;

  window.RecovIcons = {
    // ── what can be searched ──
    removable: icon(
      ["M12.5 20.75H7.25a1.5 1.5 0 0 1-1.5-1.5V4.75a1.5 1.5 0 0 1 1.5-1.5h7l4 3.9v5.6", "M9.25 6.25v2.5", "M11.9 6.25v2.5", "M14.55 7.1v1.65"].map(line),
      [[18.25, 15.5, 0.75], [17.8, 18.15, 1], [15.6, 20.2, 1.3]]),
    external: icon(
      ["M13.75 17.75H5.25a2 2 0 0 1-2-2v-7.5a2 2 0 0 1 2-2h13.5a2 2 0 0 1 2 2v2.25", "M6.75 12h5"].map(line),
      [[20.75, 13, 0.75], [20.1, 15.5, 1], [17.5, 17.3, 1.3]]),
    internal: icon(
      [line("M12.75 20.75h-6.5a2 2 0 0 1-2-2V5.25a2 2 0 0 1 2-2h11.5a2 2 0 0 1 2 2v7.5"), ring(12, 10.25, 4), line("m12 10.25 3.6 5")],
      [[19.75, 15.5, 0.75], [19.2, 18.2, 1], [16.6, 20.2, 1.3]]),
    image: icon([line(PAGE), line(FOLD), ring(11, 13.75, 2.6)], PAGE_T),
    volume: icon(
      ["M13.25 16.75H5.5a2 2 0 0 1-2-2v-5.5a2 2 0 0 1 2-2h13a2 2 0 0 1 2 2v1.25", "M7 12h4"].map(line),
      [[20.5, 13, 0.75], [19.7, 15.2, 1], [17, 16.4, 1.3]]),
    android: icon([line(PHONE), line("M10.75 5.9h2.5")], PHONE_T),
    "ios-backup": icon([line(PHONE), line("M12 7.75v5.75"), line("m9.75 11.4 2.25 2.2 2.25-2.2")], PHONE_T),
    // ── what can be found ──
    photos: icon([line(FRAME), line("m4.25 16.2 4.2-4.2 3.3 3.3 2.1-2.1 1.9 1.8"), ring(15.4, 8.7, 1.5)], FRAME_T),
    videos: icon([line(FRAME), line("M10 9.1v5.8l4.9-2.9Z")], FRAME_T),
    audio: icon(
      [line("M9.25 17V6.4l9-2.15v6.5"), ring(6.9, 17, 2.35)],
      [[18.25, 13, 0.75], [18.1, 15.1, 1], [16.1, 16.6, 1.5]]),
    documents: icon([line(PAGE), line(FOLD), line("M8.75 12h5.75"), line("M8.75 15.25h3.5")], PAGE_T),
    archives: icon(
      ["M13 20.25H6.5a1.5 1.5 0 0 1-1.5-1.5v-10", "M19 8.75v3.5", "M4.75 4.25h14.5a.75.75 0 0 1 .75.75v3a.75.75 0 0 1-.75.75H4.75A.75.75 0 0 1 4 8V5a.75.75 0 0 1 .75-.75Z", "M10 12.25h4"].map(line),
      [[19, 15, 0.75], [18.6, 17.6, 1], [16.4, 19.7, 1.3]]),
    everything: icon(
      ["M5 3.75h4.5a1 1 0 0 1 1 1v4.5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1v-4.5a1 1 0 0 1 1-1Z", "M14.5 3.75H19a1 1 0 0 1 1 1v4.5a1 1 0 0 1-1 1h-4.5a1 1 0 0 1-1-1v-4.5a1 1 0 0 1 1-1Z", "M5 13.75h4.5a1 1 0 0 1 1 1v4.5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1v-4.5a1 1 0 0 1 1-1Z"].map(line),
      [[19.4, 14.6, 0.85], [17.1, 16.7, 1.15], [14.7, 19, 1.5]]),
    other: icon([line(PAGE), line(FOLD)], PAGE_T),
    // ── where to look on a phone ──
    trash: icon(
      ["M4.5 6.75h15", "M9.5 6.75v-2.5h5v2.5", "m6.25 6.75.9 12.6a1.5 1.5 0 0 0 1.5 1.4h4", "m17.75 6.75-.45 6"].map(line),
      [[17.1, 15.4, 0.75], [16.8, 18, 1], [15, 20.1, 1.3]]),
    chat: icon(
      ["M13.5 17.25h-2.25L7 20.5v-3.25H5.25a1.5 1.5 0 0 1-1.5-1.5v-9.5a1.5 1.5 0 0 1 1.5-1.5h13.5a1.5 1.5 0 0 1 1.5 1.5v4", "M7.75 9.25h8.5", "M7.75 12.5h4.5"].map(line),
      [[20.25, 12.9, 0.75], [19.6, 15.3, 1], [17, 17, 1.3]]),
    thumbnails: icon(
      [line("M4.75 4.25h6v6h-6Z"), line("M13.75 4.25h5.5v6h-5.5Z"), line("M4.75 13.25h6v6.5h-6Z")],
      [[19, 14, 0.75], [17.3, 16.2, 1], [15, 18.7, 1.3]]),
    folders: icon(
      ["M13.25 18.75h-8a1.5 1.5 0 0 1-1.5-1.5v-10.5a1.5 1.5 0 0 1 1.5-1.5h4l2 2.25h7.5a1.5 1.5 0 0 1 1.5 1.5v2.25"].map(line),
      [[20.25, 13.6, 0.75], [19.7, 16.2, 1], [17.1, 18.2, 1.3]]),
    // ── how it looks for them ──
    // Every kind of file; a folder with its files still in it; one file found among faded ones.
    smart: picture(mini(1, 13, -7, PAPER_PAGE) + mini(133, 11, 6, ZIP) + mini(98, 15, 4, FILM) + mini(66, 9, -4, SONG) + mini(25, 15, 3, PHOTO)),
    quick: picture(fill("#c97c14", "M2 16a4 4 0 0 1 4-4h17l6 6h61a4 4 0 0 1 4 4v14H2Z") + mini(58, 6, 9, SONG) + mini(6, 10, -5, PHOTO) + mini(38, 2, 4, PAPER_PAGE)
      + fill(AMBER, "M2 30h92a3 3 0 0 1 3 3.4l-2.6 20a4 4 0 0 1-4 3.6H6.6a4 4 0 0 1-4-3.6L0 33.4A3 3 0 0 1 2 30Z") + fill(PAPER, "M11 42h24v3.2H11ZM11 48.5h15v3.2H11Z")),
    deep: picture(`<g opacity="0.3">${mini(1, 12, 0, PAPER_PAGE)}${mini(93, 14, 0, SONG)}${mini(134, 12, 0, ZIP)}</g>`
      + `<path stroke="${AMBER}" stroke-width="7" stroke-linecap="round" d="m77 43 11 11"/><circle cx="59" cy="27" r="25" fill="${PAPER}"/>`
      + `<clipPath id="lens"><circle cx="59" cy="27" r="21.5"/></clipPath><g clip-path="url(#lens)"><g transform="translate(26 1) scale(1.38)">${HILLS}</g></g>`),
    "pic-photos": small(48, 38, PHOTO), "pic-videos": small(46, 36, FILM), "pic-audio": small(40, 40, SONG),
    "pic-documents": small(34, 42, PAPER_PAGE), "pic-archives": small(36, 42, ZIP),
    "pic-everything": small(74, 60, `<g transform="scale(0.7)">${at(0, 3, 0, PHOTO)}${at(58, 1, 0, SONG)}${at(6, 48, 0, PAPER_PAGE)}${at(54, 50, 0, FILM)}</g>`),
    // ── what came back ──
    saved: icon([line("M12 7.75V12l2.75 1.75"), line("M4.6 13.4a7.6 7.6 0 1 0 2.2-6.8"), line("M4.5 4.5v3.9h3.9")]),
    names: icon(
      ["M13.25 18.75h-8a1.5 1.5 0 0 1-1.5-1.5v-10.5a1.5 1.5 0 0 1 1.5-1.5h4l2 2.25h7.5a1.5 1.5 0 0 1 1.5 1.5v2.25", "m8.5 13 2.2 2.2 4.3-4.4"].map(line),
      [[20.25, 13.6, 0.75], [19.7, 16.2, 1], [17.1, 18.2, 1.3]]),
    damaged: icon([line("M5.5 11V4.75A1.5 1.5 0 0 1 7 3.25h6.75L18.5 8v3"), line(FOLD), line("m5.5 14.25 2.9-1.9 2.4 2.3 2.7-2.3 5 2")], [[6.6, 18, 0.75], [9.6, 19.4, 1], [13.2, 19.6, 1.3]]),
    broken: icon([line(PAGE), line(FOLD), line("m9.25 11.75 4.25 4.25"), line("m13.5 11.75-4.25 4.25")], PAGE_T),
    // ── the app's own ──
    // The arrow of the app icon: three dots, then the arc, then the tip.
    refresh: icon(
      ["M5.35 11.2a6.8 6.8 0 0 0 12.9 3.6 6.8 6.8 0 0 0 .4-3.4", "m15.6 12.6 3-2.4 2 3.2"].map(line),
      [[14, 5.1, 0.7], [10.6, 5, 0.95], [7.4, 6.9, 1.25]]),
    past: icon(
      [line("M12 7.5V12l3 1.9"), line("M12.4 19.75a7.75 7.75 0 1 0-8-9.6"), line("M4 5.9v4.4h4.4")],
      [[4.9, 14.4, 0.75], [6.5, 17, 1], [9.3, 19, 1.3]]),
    // A gear made of the dots themselves.
    settings: `<svg class="ri" viewBox="0 0 24 24" aria-hidden="true" focusable="false"><g class="ri-l">${ring(12, 12, 3.1)}</g><g class="ri-t ri-gear">${dots(
      Array.from({ length: 8 }, (_, i) => [+(12 + 7.4 * Math.cos((i * Math.PI) / 4)).toFixed(2), +(12 + 7.4 * Math.sin((i * Math.PI) / 4)).toFixed(2), 1.45]))}</g></svg>`,
    cup: icon(
      ["M4.75 9.75h11.5v5a4.5 4.5 0 0 1-4.5 4.5h-2.5a4.5 4.5 0 0 1-4.5-4.5Z", "M16.25 11h1.4a2.1 2.1 0 0 1 0 4.2h-1.4"].map(line),
      [[9.4, 7, 0.75], [11.2, 5.2, 0.95], [9.9, 3, 1.15]]),
    folder: icon(["M13.25 18.75h-8a1.5 1.5 0 0 1-1.5-1.5v-10.5a1.5 1.5 0 0 1 1.5-1.5h4l2 2.25h7.5a1.5 1.5 0 0 1 1.5 1.5v2.25"].map(line),
      [[20.25, 13.6, 0.75], [19.7, 16.2, 1], [17.1, 18.2, 1.3]]),
    back: icon(["m14.5 5.5-6.5 6.5 6.5 6.5"].map(line)),
    next: icon(["m9.5 5.5 6.5 6.5-6.5 6.5"].map(line)),
    close: icon(["m6.5 6.5 11 11", "m17.5 6.5-11 11"].map(line)),
    check: icon(["m5.5 12.5 4.25 4.25 8.75-9.25"].map(line)),
    update: icon(["M12 3.75v9.5", "m7.75 9.75 4.25 4.25 4.25-4.25"].map(line), [[7.5, 18.75, 0.9], [12, 18.75, 1.15], [16.5, 18.75, 1.45]]),
    lock: icon(["M8 10.5V8a4 4 0 0 1 8 0v2.5", "M13 20.25H7a1.5 1.5 0 0 1-1.5-1.5v-6.75A1.5 1.5 0 0 1 7 10.5h10a1.5 1.5 0 0 1 1.5 1.5v.75"].map(line), [[18.5, 15.5, 0.75], [18.1, 17.9, 1], [15.9, 19.7, 1.3]]),
  };
})();
