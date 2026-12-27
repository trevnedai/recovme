# Notice

RecovMe
Copyright © 2026 Dhan Denvert Asuncion

RecovMe is free software: you can redistribute it and/or modify it under the terms of the
GNU General Public License as published by the Free Software Foundation, either version 3 of
the License, or (at your option) any later version, with the additional terms below. See
[LICENSE](LICENSE).

## Additional terms (GNU GPL version 3, section 7)

These terms apply to RecovMe's own code and files: everything in this repository except the
third-party programs listed at the end, which keep their own licenses.

1. **Author attribution (section 7b).** Copies and modified versions must keep the notice
   "RecovMe by Dhan Denvert Asuncion" (or "© Dhan Denvert Asuncion") where the original shows
   it: in the app's Settings, in this file, and in the copyright headers of the source files.
   A modified version may add its own notices next to it.

2. **Modified versions must say so (section 7c).** A modified version must not claim to be,
   or look like, the official RecovMe. Its name, window title, installer, website and store
   listings must make clear that it is a different program, for example "BasedOnRecovMe
   (a modified version of RecovMe)", and must not suggest that it is made or endorsed by
   Dhan Denvert Asuncion.

3. **No trademark rights (section 7e).** The license grants no rights to the name "RecovMe",
   the RecovMe logo and icon, or the recovme.app domain. See [TRADEMARKS.md](TRADEMARKS.md).

Anyone who receives RecovMe may remove these additional terms only where section 7 of the GPL
allows it.

## Brand assets

The RecovMe name, logo, app icon (`src/icon.png`, `src-tauri/icons/`, `scripts/icon-source.png`,
`site/assets/icon-256.png`, `site/assets/favicon.png`) and banner artwork (`src/banner.webp`,
`site/assets/banner.webp`, `site/assets/og.png`) identify the official RecovMe. Unmodified official builds may be shared with them. Modified versions must
replace them (see TRADEMARKS.md).

## Font

The app's headings are set in **Outfit** (`src/fonts/outfit-latin.woff2`) © 2021 The Outfit Project
Authors (https://github.com/Outfitio/Outfit-Fonts), under the SIL Open Font License 1.1 (see
`src/fonts/OFL-Outfit.txt`). It keeps that license.

## Third-party programs bundled with RecovMe

Separate programs under their own licenses. RecovMe runs them as they are and doesn't change
them.

- **PhotoRec** © Christophe Grenier, CGSecurity — GPL-2.0-or-later.
  - On a Mac: built unchanged from the TestDisk & PhotoRec 7.3 development source, commit
    f9e57dc98be47a952078e6a7f54cb134bddfb141 (https://github.com/cgsecurity/testdisk). It
    includes libjpeg-turbo (IJG License, Modified BSD License and zlib License): "This software
    is based in part on the work of the Independent JPEG Group."
  - On Windows: CGSecurity's official TestDisk & PhotoRec 7.2 for 64-bit Windows
    (https://www.cgsecurity.org/wiki/TestDisk_Download), with the libraries it comes with:
    the Cygwin runtime (cygwin1.dll, LGPL-3.0-or-later, https://cygwin.com) and others, such as
    libjpeg, zlib and ncurses, under their own licenses.
- **The Sleuth Kit 4.15.0** (`tsk_recover`, and on Windows the libraries it loads) © Brian
  Carrier and contributors — IBM Public License, Common Public License and others (see
  `licenses/` in its engine folder). Source:
  https://github.com/sleuthkit/sleuthkit/releases/tag/sleuthkit-4.15.0
- **adb** from Android SDK Platform-Tools 37.0.3 © Google — Apache-2.0, from the Android Open
  Source Project (see `NOTICE.txt` in its engine folder). Source:
  https://android.googlesource.com/platform/packages/modules/adb

The complete source code of these programs is at the links above. For at least three years after
each RecovMe release, anyone can also get the complete source code of the versions in that release,
at no charge, by writing to support@dcegno.com.
