# Virtual drives for the Windows test: made, formatted and taken away again.
# Every step finds its drive through the drive's own file, never by a number or
# a letter alone, so no other drive can be touched. Only runs on GitHub's machine.
param(
  [Parameter(Mandatory)][ValidateSet('make', 'format', 'flush', 'saved-copy', 'list-saved')][string]$Do,
  [Parameter(Mandatory)][string]$File,
  [int]$MB,
  [ValidateSet('exFAT', 'FAT32', 'NTFS')][string]$Fs,
  [string]$Label,
  [ValidatePattern('^[R-U]$')][string]$Letter
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
  throw 'This script formats drives. It only runs on GitHub''s own test machine.'
}

function Get-TestPartition {
  $image = Get-DiskImage -ImagePath $File
  if (-not $image.Attached) { throw "$File is not attached" }
  $disk = Get-Disk -Number $image.Number
  if ($disk.IsBoot -or $disk.IsSystem) { throw 'That is the computer''s own drive.' }
  $part = Get-Partition -DiskNumber $image.Number | Where-Object { $_.DriveLetter -eq $Letter }
  if (-not $part) { throw "$File has no volume ${Letter}:" }
  $part
}

switch ($Do) {
  'make' {
    if (Test-Path $File) { throw "$File exists already" }
    $steps = New-TemporaryFile
    "create vdisk file=""$File"" maximum=$MB type=expandable" | Set-Content -Encoding ascii $steps
    diskpart /s $steps | Out-Null
    if ($LASTEXITCODE -ne 0 -or -not (Test-Path $File)) { throw 'diskpart could not make the virtual drive' }
    Mount-DiskImage -ImagePath $File -StorageType VHD -NoDriveLetter | Out-Null
    $number = (Get-DiskImage -ImagePath $File).Number
    Initialize-Disk -Number $number -PartitionStyle MBR
    New-Partition -DiskNumber $number -UseMaximumSize -DriveLetter $Letter | Out-Null
    Get-TestPartition | Format-Volume -FileSystem $Fs -NewFileSystemLabel $Label -Force | Out-Null
  }
  'format' {
    # A quick format, like a camera or Explorer does it.
    Get-TestPartition | Format-Volume -FileSystem $Fs -NewFileSystemLabel $Label -Force | Out-Null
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
