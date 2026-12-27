# RecovMe 0.4.0: the new look

The interface is rebuilt around one idea, and everything on the screen follows from it.

## What the design holds to

| Rule | What it means here |
|---|---|
| Simple and uncrowded | One question on each screen. The sidebar is gone. |
| Dots travel somewhere and become something | They never burst for show: they form the drive, the arrow, the number. |
| One living field | The same dots lie behind the whole app. |
| No pills or capsules | Not round buttons, chips or steps. |
| Our own switch | A file that slides home along three dots. |
| Our own icons | Every icon has a corner missing, and three dots are bringing it back. |
| It answers to touch | Tiles give way, dots light up round the pointer, icons draw themselves again. |
| Effects fit the app | Every effect is made from what RecovMe does. Nothing borrowed. |
| Dark first | Dark by default; Light and Match This Computer in Settings. |
| Fast on old computers | The dots sleep when nothing moves, and slow computers get a still picture. |

## The idea: the way back

RecovMe's icon is a trail of dots that grows into an arrow and brings files home. The whole app is
now made of that. Lost pieces are dots. When RecovMe finds something, the dots come together.

1. **Home.** The dots are the RecovMe icon. Point at a drive and they become that drive.
2. **Choose.** The drive stands there in dots, in 3D. Each kind of file has its own colour, and
   switching one on lights up its pieces inside the drive.
3. **Scan.** The icon's arrow is the progress: it comes round, dot by dot, and closes at 100%.
   The number in the middle is a dot matrix. Under it the **drive map** shows which part has been
   read and where files were found.
4. **Files.** The dots become the number of files that came back.

## What it can do now that it could not

- Drive map, with what was found where.
- Photos open large, while the scan runs and after it, with the arrow keys.
- Past recoveries: every finished scan, with a button that opens its folder.
- A drive that is plugged in appears by itself (Mac: within about 15 seconds; Windows: when you come back to
  RecovMe, because asking Windows is heavy).
- The time of day a scan should end, not only the time left.
- Nothing found? It says what to try next, and one button does it.
- It remembers what kinds of files and which scan you chose.
- F5, Ctrl+R and the right-click menu can no longer reload the window in the middle of a scan.
- The scan's progress on the Dock or taskbar icon, and the icon asks for attention when a scan ends
  while RecovMe is in the background.
- Settings: look, movement, updates, help, licenses, all in one place.
- Keys: Ctrl/Cmd+O disk image, Ctrl/Cmd+R refresh, Ctrl/Cmd+comma settings, Escape back.

## Rules of the look

- Colours come from the icon: deep green ground, teal for the drive, coral to amber for what comes
  back, cream for paper. Flat colours, no gradients on surfaces, no glows.
- Amber is the one main button. Coral text is a warning.
- Headings, numbers and buttons: Outfit. Long text: the computer's own font.
- Everything an effect shows is true: the map, the ring and the numbers come from the scan.
- Movement off (Settings, or the computer's Reduce Motion): the same pictures, standing still.
- No WebGL: plain icons, a plain bar and plain numbers. Nothing is lost.
- No `style="..."` in markup, no inline scripts: the window's security policy stays as strict as it was.
- Nothing is downloaded: the font and every drawing are inside the app.
- While a scan runs the dots move only when the scan has news, so the computer works for the scan.

## Files

- `src/icons.js` the icon set. `src/dots.js` the living dots (movement, shapes, drawing).
- `src/app.js` the app. `src/demo.js` sample data for looking at the interface without a drive
  (open `src/index.html?demo=setup`, `scan`, `done`, `empty`).
- `src-tauri`: no Rust code changed. Only the version, the window's first colour, and three small
  window permissions: set the title bar's look, show progress on the Dock or taskbar icon, and ask
  for attention.

## Checked, and not checked yet

- Looked at with sample data in Chrome: every screen, dark and light, 1120x780 and 900x640, Reduce
  Motion, no WebGL, and the main keys.
- Not yet: the real app, WebKit (Mac), WebView2 (Windows), a real scan, and the build itself.
