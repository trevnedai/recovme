# RecovMe — Copyright © 2026 Dhan Denvert Asuncion
# SPDX-License-Identifier: GPL-3.0-or-later (with additional terms: see NOTICE.md)
# Downloads the official Windows builds of the two recovery engines into
# src-tauri/resources/engines so the installer carries them.
#   PhotoRec 7.2 (CGSecurity, 64-bit)   The Sleuth Kit (tsk_recover)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$root = Split-Path -Parent $PSScriptRoot
$out = Join-Path $root 'src-tauri/resources/engines'
$tmp = Join-Path ($env:RUNNER_TEMP ?? $env:TEMP) 'recovme-engines'
$testdiskVersion = $env:TESTDISK_WIN_VERSION ?? '7.2'
$tskVersion = $env:TSK_VERSION ?? '4.15.0'

# Every download is checked against the SHA-256 its publisher lists, so a
# tampered file stops the build instead of shipping inside the signed installer.
# Change a version here together with its hash.
$sha256 = @{
  'testdisk-7.2.win64.zip'           = 'e97e203ce77b6b1a3a37d01beccf069dc6c4632b579ffbb82ae739cdda229f38' # cgsecurity.org/testdisk_sha256.txt
  'sleuthkit-4.15.0-win32.zip'       = 'c2ebab8105b893d97bd8ce35b88e01985e2a106efc97f03adf95840a631b20ce' # GitHub release digest
}
function Assert-Hash([string]$file, [string]$name) {
  $want = $sha256[$name]
  if (-not $want) { throw "No checksum recorded for $name. Add it to `$sha256 before changing the version." }
  $got = (Get-FileHash -Algorithm SHA256 $file).Hash.ToLower()
  if ($got -ne $want) { throw "Checksum mismatch for $name`n  expected $want`n  got      $got" }
  Write-Host "  checksum OK: $name"
}

Remove-Item -Recurse -Force $tmp, (Join-Path $out 'photorec'), (Join-Path $out 'tsk'), (Join-Path $out 'adb') -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $tmp, (Join-Path $out 'photorec'), (Join-Path $out 'tsk') | Out-Null

Write-Host "── PhotoRec $testdiskVersion ──"
$zip = Join-Path $tmp 'testdisk.zip'
$urls = @(
  "https://www.cgsecurity.org/testdisk-$testdiskVersion.win64.zip",
  "https://www.cgsecurity.org/Download_and_donate.php/testdisk-$testdiskVersion.win64.zip"
)
$ok = $false
foreach ($u in $urls) {
  try {
    Invoke-WebRequest -Uri $u -OutFile $zip -UseBasicParsing
    if ((Get-Item $zip).Length -gt 1MB) { $ok = $true; break }
  } catch { Write-Host "  $u failed: $_" }
}
if (-not $ok) { throw 'Could not download PhotoRec for Windows' }
Assert-Hash $zip "testdisk-$testdiskVersion.win64.zip"
Expand-Archive $zip (Join-Path $tmp 'testdisk') -Force
$exe = Get-ChildItem (Join-Path $tmp 'testdisk') -Recurse -Filter 'photorec_win.exe' | Select-Object -First 1
if (-not $exe) { throw 'photorec_win.exe not found in the download' }
# Keep PhotoRec and its Cygwin runtime; leave out the Qt GUI (large, unused).
Get-ChildItem $exe.DirectoryName | Where-Object {
  $_.Name -notmatch '^(qphotorec|Qt\d|Qt6|Qt5|platforms|imageformats|styles|iconengines|translations)'
} | ForEach-Object { Copy-Item $_.FullName (Join-Path $out 'photorec') -Recurse -Force }

Write-Host "── The Sleuth Kit $tskVersion ──"
$tzip = Join-Path $tmp 'tsk.zip'
Invoke-WebRequest -Uri "https://github.com/sleuthkit/sleuthkit/releases/download/sleuthkit-$tskVersion/sleuthkit-$tskVersion-win32.zip" -OutFile $tzip -UseBasicParsing
Assert-Hash $tzip "sleuthkit-$tskVersion-win32.zip"
Expand-Archive $tzip (Join-Path $tmp 'tsk') -Force
$bin = Get-ChildItem (Join-Path $tmp 'tsk') -Recurse -Filter 'tsk_recover.exe' | Select-Object -First 1
if (-not $bin) { throw 'tsk_recover.exe not found in the download' }
# Only tsk_recover and the DLLs it loads; the other TSK tools aren't used.
Copy-Item $bin.FullName (Join-Path $out 'tsk') -Force
Get-ChildItem $bin.DirectoryName -Filter '*.dll' | ForEach-Object { Copy-Item $_.FullName (Join-Path $out 'tsk') -Force }
$lic = Get-ChildItem (Join-Path $tmp 'tsk') -Recurse -Directory -Filter 'licenses' | Select-Object -First 1
if ($lic) { Copy-Item $lic.FullName (Join-Path $out 'tsk/licenses') -Recurse -Force }

Write-Host '── Smoke test ──'
$v = & (Join-Path $out 'photorec/photorec_win.exe') /version 2>&1 | Out-String
if ($LASTEXITCODE -ne 0 -or $v -notmatch 'PhotoRec') { throw "PhotoRec did not start: $v" }
$v.Split("`n") | Select-Object -First 3 | ForEach-Object { Write-Host $_ }
$t = & (Join-Path $out 'tsk/tsk_recover.exe') -V 2>&1 | Out-String
if ($LASTEXITCODE -ne 0 -or $t -notmatch 'Sleuth') { throw "tsk_recover did not start: $t" }
Write-Host $t
Get-ChildItem -Recurse $out | Measure-Object -Property Length -Sum | ForEach-Object { "Engines: {0:N1} MB" -f ($_.Sum / 1MB) }
