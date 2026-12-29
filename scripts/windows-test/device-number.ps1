# Asks Windows which disk and partition a drive letter stands for (only asks,
# opens the drive for nothing else). Prints "<disk> <partition>".
param([Parameter(Mandatory)][ValidatePattern('^[A-Z]$')][string]$Letter)
$ErrorActionPreference = 'Stop'
Add-Type -Namespace Test -Name Disk -MemberDefinition @'
[DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
public static extern Microsoft.Win32.SafeHandles.SafeFileHandle CreateFileW(string name, uint access, uint share, IntPtr security, uint how, uint flags, IntPtr template);
[DllImport("kernel32.dll", SetLastError = true)]
public static extern bool DeviceIoControl(Microsoft.Win32.SafeHandles.SafeFileHandle handle, uint code, IntPtr from, int fromSize, int[] to, int toSize, out int size, IntPtr overlapped);
'@
$drive = [Test.Disk]::CreateFileW("\\.\${Letter}:", 0, 3, [IntPtr]::Zero, 3, 0, [IntPtr]::Zero)
if ($drive.IsInvalid) { throw "Windows can't open ${Letter}:" }
$answer = New-Object int[] 3
$size = 0
# IOCTL_STORAGE_GET_DEVICE_NUMBER
$ok = [Test.Disk]::DeviceIoControl($drive, 0x2D1080, [IntPtr]::Zero, 0, $answer, 12, [ref]$size, [IntPtr]::Zero)
$drive.Dispose()
if (-not $ok) { throw "Windows gives no number for ${Letter}:" }
"$($answer[1]) $($answer[2])"
