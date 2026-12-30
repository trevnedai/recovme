# What's New in RecovMe

## 0.4.0 (December 2026)

The biggest update so far. In short:

- **New look:** every screen is new, with a map of the drive while it is searched.
- **Real names after a format:** on Windows, and on a Mac for disk images.
- **Honest results:** how likely a recovery is before the scan, and how many files
  really open after it.
- **Drives and memory cards only:** phones and phone backups are no longer offered.
- **Lighter and smaller:** easier on older computers, and a smaller download.

### The new look

- **A completely new look.** RecovMe is now made of living dots, like the trail in
  its icon. They come together into the drive you point at, and into the arrow that
  shows how far a scan is. Dark by default; Light and Match This Computer are in
  Settings. Every kind of file has its own small picture, and the RecovMe icon now
  stands on the same dark background with teal dots.
- **Drive Map.** While a scan runs you see which part of the drive has been read,
  and where files were found.
- **Photos open large,** during and after a scan. The arrow keys go to the next.
- **A look at your files.** After a scan you see the photos that came back, and a few
  videos, sounds, documents and archives by name. A click shows where they are.
- **The result on one screen.** How many files came back, how many open completely, and a
  look at them, next to each other instead of on a long page. *Still Missing Something?*
  holds the tips, and what was set aside. Beside it are the code to buy me a coffee, if
  you want to, and our other apps on a dotted trail to dcegno.com. RecovMe itself still
  loads nothing from there: a click opens your browser.
- **Past Recoveries.** Every finished scan that brought files back, with a button
  that opens its folder. The list stays on your computer, and you can clear it.
- **Drives appear by themselves** when you plug them in (on Windows, when you come
  back to RecovMe).
- A scan says what time it should be done, shows its progress on the Dock or
  taskbar icon, and asks for your attention when it has finished.
- **Honest results.** RecovMe counts how many of the checked files open completely,
  and says what else you can try, with a button that does it. Before a scan it
  says plainly that no app can know the percentage yet.
- RecovMe remembers which files you looked for and which scan you chose.
- F5, Ctrl+R and the right-click menu can no longer reload the window during a scan.
- After a format, files keep the full names the old folders have for them
  (letter.docx, in DCIM/100CANON), instead of a short copy such as LETTE~3.DOC.
- **All File Types** no longer writes blank files for the empty space on a drive.
  On an empty card that used to take as much room as the card itself.
- **Lighter on older computers.** The dots draw only as many pictures as they need,
  a computer without a graphics card gets less to draw from the start, and the
  search lets your other programs go first when the processor is busy.
- The small files a Mac adds to memory cards by itself no longer count as damaged
  photos, so the number of files that open completely is right.
- **Drives and memory cards only.** Android phones and iPhone or iPad backups are no
  longer offered: RecovMe could only copy what was still there, so it disappointed
  more often than it helped. *Lost Files on a Phone?* now says where to look instead.
  Without Google's Android tool, RecovMe is also a smaller download: 11 MB instead of
  19 on a Mac, 23 MB instead of 26 on Windows.
- **Settings:** look, movement (turn the dots off), updates, help and licenses in
  one place. RecovMe also follows the computer's Reduce Motion setting.

### More files, with their real names

- **Fixed: Deep Scan on Windows could not open exFAT and FAT32 drives,** which most
  memory cards and USB sticks are. The scan then said that it couldn't read the drive,
  or that Deep Scan had stopped because of a problem. NTFS drives were not affected.
  If that happened to you, scan the card or stick again.
- **Fixed: a Deep Scan of a whole drive searched only its first partition** when the
  drive had several, on Mac and Windows. Now it searches the drive from beginning to end.
- **Fixed: Deep Scan could skip files on some cards and drives,** because it guessed
  where files can begin. Now it looks everywhere.
- **Fixed on Windows: during a Deep Scan the percentage could stand still,** although
  the scan itself went on. Now it shows how far the scan really is.
- **Real names from formatted memory cards.** When a memory card or USB stick
  (FAT or exFAT) was formatted, RecovMe now finds the folders left from before
  and brings the files back with their real names and folders, such as
  DCIM/100CANON/IMG_1234.JPG, instead of made-up names. It finds what was in
  deleted folders the same way. A file that has been saved over since is left
  out. This works on Windows, and on a Mac for disk images; Mac drives come
  later. On a failing card, a place that can't be read is read only once and
  stepped over, and RecovMe stops and suggests Safe Copy when too many fail.
- **Pictures from damaged RAW photos.** When a camera RAW photo (CR2, NEF, ARW,
  DNG, RAF and others) comes back cut short, RecovMe saves the full-size JPEG
  picture the camera keeps inside it, named "… (from RAW).jpg".
- The damage check now also reads RAW photos and TIFF pictures.
- A recovered file named like a Windows device (CON, NUL, AUX, COM1…) gets a
  "_" in front, so Windows can save it.

### Safer, and clearer about what can be done

- **Windows' saved copies.** Windows keeps saved copies of a drive (System
  Restore, Windows Backup). RecovMe looks in them first and brings back deleted
  files whole, with their names and folders, even from an SSD. It only reads
  them: it never makes, changes or deletes one.
- **Safe Copy for a failing drive (Windows).** When Windows reports that a drive
  is failing, RecovMe offers to read it only once, into a copy in the save
  folder, skipping damaged areas, and then searches the copy. A map in GNU
  ddrescue's format lists any part that couldn't be read.
- Files that can't be sorted are kept in a "_Not sorted" folder, and the end of
  the scan says so.
- **About & Licenses** (in Settings): the license, the programs RecovMe uses, and
  how to use it responsibly.
- Mac: when the advice for a drive mentions Time Machine, a button opens it.
- Security: results folders are private to the account that ran the scan, the
  window can only show pictures from the current results folder, and scans keep
  tighter control of where they write.
- **Chances check.** Before a scan, RecovMe says how likely it is to find
  anything on the drive you picked, why, and what to try first. It also tells
  you when a drive is locked with BitLocker or comes from a NAS.
- **Damage check.** RecovMe reads the structure of each recovered photo, video,
  document and archive. Files that are cut short or overwritten go into their
  own folders, and "Damaged files.txt" says what is wrong with each one.
- System and cache files (folder settings, thumbnail caches) are set aside, and
  small preview pictures are spotted by their size in pixels too.
- Quick Scan now reads only the drive formats it is made for (FAT, exFAT and
  NTFS) and is told which one, instead of guessing.
- Mac: if a scan can't start after you enter your password, RecovMe says so
  within a minute and tells you what to change, instead of waiting in silence.
- Security: scans are set up more carefully, and RecovMe checks each recovery
  tool right before it starts.
- Updated the libraries inside RecovMe and the tools that build and publish it.

## 0.3.3 (November 2026)

- Files copied from iPhone backups and Android phones keep safe, tidy names. A
  "/" in a name (like a voice memo called "Meeting 3/4") no longer makes an
  extra folder.
- Security: the built-in SQLite library that reads iPhone backups is updated.

## 0.3.2 (November 2026)

- Security: RecovMe now trusts a new update-signing key, kept with a safe offline backup. Nothing else changes, and updates keep arriving automatically.

## 0.3.1

- The update bar has a **What's New** link, so you can read what changed before
  updating.
- The first release delivered by automatic update: if you have 0.3.0, RecovMe
  offers this version by itself.

## 0.3.0 — Automatic Updates

RecovMe now keeps itself up to date. When a new version is out, a bar says
so, and **Update and Restart** downloads it, installs it and opens RecovMe
again. It never interrupts a scan.

- Every update is signed, and RecovMe refuses any download that isn't signed
  with its own key.
- The check only asks GitHub whether a newer version exists. Your files never
  leave your computer. Turn it off under **Check for Updates** at the bottom of
  the sidebar.
- If you have 0.1.0 or 0.2.0, install 0.3.0 by hand once: those versions can't
  update themselves. From 0.3.0 on, updates are automatic.

### Genuine copies
- Get RecovMe only from recovme.app or its GitHub Releases page. Each release now
  lists `SHA256SUMS.txt` so you can check a download is the official one, and the
  app links to recovme.app at the bottom of the sidebar.
- The name, logo and icon are RecovMe's own: modified versions must use their own
  name and say they are not the official RecovMe (see NOTICE.md and TRADEMARKS.md).

## 0.2.0 — Phones and Tablets

RecovMe can now help with Android phones and iPhone or iPad backups, in the
same app, under **Phones & Tablets** in the sidebar.

**Please read this first.** A phone can't be searched block by block like a
memory card. iPhones never allow it, and Android phones encrypt their storage
and wipe the space of deleted files. So RecovMe only brings back files that
still exist somewhere. Files that are fully deleted from a phone can't be
brought back by RecovMe or by any other app. The app says this before every
first phone scan, and lists what it can and can't bring back.

### Android (USB debugging)
Copies, without changing anything on the phone:
- the system trash: photos and videos deleted in about the last 30 days, with
  their original names put back
- the trash of Samsung Gallery and My Files (back in their original folder),
  Xiaomi, Huawei, OPPO, OnePlus, vivo and Files by Google
- photos and downloads that never finished saving
- Telegram's cache (everything viewed in chats, even if never saved), and media
  from WhatsApp (statuses included), Telegram, Viber and other chat apps
- thumbnail previews (mostly useful on phones older than Android 10)
- optionally, everything in the phone's own folders

Files without an extension are recognised by their content.

### iPhone and iPad (backups on this computer)
Reads Finder, iTunes and Apple Devices backups, encrypted ones too (the
password is never saved), without changing them:
- Camera Roll with original names; photos that were in Recently Deleted and the
  Hidden album each get their own folder
- previews of photos kept only in iCloud, when the backup has one
- messages that were in Messages → Recently Deleted (iOS 16 and later), as a
  text file, with their photos
- Messages and WhatsApp attachments, voice memos with their titles, Notes
  attachments and app documents

Before making a new backup, archive the old one (Manage Backups → right-click
→ Archive): a new backup replaces it.

## 0.1.0
First release: Quick Scan and Deep Scan for cards, USB sticks and drives.
