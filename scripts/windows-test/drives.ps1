# Virtual drives for the Windows test: made, formatted and taken away again.
# Every step finds its drive through the drive's own file, and goes on only if
# Windows' disk number and the size belong to that file, so no other drive can
# be touched. Only runs on GitHub's machine.
param(
  [Parameter(Mandatory)][ValidateSet('make', 'format', 'flush', 'saved-copy', 'list-saved')][string]$Do,
  [Parameter(Mandatory)][string]$File,
  [Parameter(Mandatory)][int]$MB,
  [ValidateSet('exFAT', 'FAT32', 'NTFS')][string]$Fs,
  [string]$Label,
  [ValidatePattern('^[R-U]$')][string]$Letter,
  # 'make' only: an empty partition of this many MB in front, without a letter.
  [ValidateRange(0, 256)][int]$Before = 0
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
  throw 'This script formats drives. It only runs on GitHub''s own test machine.'
}

# The disk this file is attached as: its number, its size, and not the computer's own.
function Get-TestDisk {
  $image = Get-DiskImage -ImagePath $File
  if (-not $image.Attached -or $null -eq $image.Number) { throw "$File is not attached" }
  $disk = Get-Disk -Number $image.Number
  if ($disk.IsBoot -or $disk.IsSystem) { throw 'That is the computer''s own drive.' }
  if ($disk.Location -ne $File) { throw "Disk $($disk.Number) is not $File but $($disk.Location)" }
  if ($disk.Size -ne [uint64]$MB * 1MB) { throw "Disk $($disk.Number) has $($disk.Size) bytes, not $MB MB" }
  $disk
}
function Get-TestPartition {
  $disk = Get-TestDisk
  $part = Get-Partition -DiskNumber $disk.Number | Where-Object { $_.DriveLetter -eq $Letter }
  if (-not $part) { throw "$File has no volume ${Letter}:" }
  $part
}
function Format-Test {
  $part = Get-TestPartition
  Write-Host "Formatting ${Letter}: on disk $($part.DiskNumber), $MB MB, as $Fs"
  $part | Format-Volume -FileSystem $Fs -NewFileSystemLabel $Label -Force | Out-Null
}

switch ($Do) {
  'make' {
    if (Test-Path $File) { throw "$File exists already" }
    $steps = New-TemporaryFile
    "create vdisk file=""$File"" maximum=$MB type=expandable" | Set-Content -Encoding ascii $steps
    diskpart /s $steps | Out-Null
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path $File)) { throw 'diskpart could not make the virtual drive' }
    Mount-DiskImage -ImagePath $File -StorageType VHD -NoDriveLetter | Out-Null
    $number = (Get-TestDisk).Number
    Initialize-Disk -Number $number -PartitionStyle MBR
    if ($Before) { New-Partition -DiskNumber $number -Size ($Before * 1MB) | Out-Null }
    New-Partition -DiskNumber $number -UseMaximumSize -DriveLetter $Letter | Out-Null
    Format-Test
  }
  'format' {
    # A quick format, like a camera or Explorer does it.
    Format-Test
  }
  'flush' {
    Get-TestPartition | Out-Null
    Write-VolumeCache -DriveLetter $Letter
  }
  'saved-copy' {
    Get-TestPartition | Out-Null
    $made = Invoke-CimMethod -ClassName Win32_ShadowCopy -MethodName Create -Arguments @{ Volume = "${Letter}:\"; Context = 'ClientAccessible' }
    if ($made.ReturnValue -ne 0) { throw "Windows made no saved copy (code $($made.ReturnValue))" }
  }
  'list-saved' {
    Get-TestPartition | Out-Null
    Get-CimInstance Win32_ShadowCopy | Sort-Object ID | ForEach-Object { "$($_.ID) $($_.InstallDate.ToString('s'))" }
  }
}
