# Paints made-up photos for the Windows test: coloured shapes, no real picture.
param([Parameter(Mandatory)][string]$Folder, [int]$Count = 14)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

$jpeg = [System.Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() | Where-Object { $_.MimeType -eq 'image/jpeg' }
$quality = New-Object System.Drawing.Imaging.EncoderParameters 1
$quality.Param[0] = New-Object System.Drawing.Imaging.EncoderParameter ([System.Drawing.Imaging.Encoder]::Quality), 90L

foreach ($i in 1..$Count) {
  $any = New-Object System.Random (1000 + $i)
  $picture = New-Object System.Drawing.Bitmap 1600, 1200
  $pen = [System.Drawing.Graphics]::FromImage($picture)
  $pen.Clear([System.Drawing.Color]::FromArgb($any.Next(256), $any.Next(256), $any.Next(256)))
  foreach ($n in 1..220) {
    $colour = [System.Drawing.Color]::FromArgb(120, $any.Next(256), $any.Next(256), $any.Next(256))
    $brush = New-Object System.Drawing.SolidBrush $colour
    $pen.FillEllipse($brush, $any.Next(-200, 1600), $any.Next(-200, 1200), $any.Next(30, 420), $any.Next(30, 420))
    $brush.Dispose()
  }
  $pen.Dispose()
  $picture.Save((Join-Path $Folder "$i.jpg"), $jpeg, $quality)
  if ($i -eq 1) { $picture.Save((Join-Path $Folder 'one.png'), [System.Drawing.Imaging.ImageFormat]::Png) }
  $picture.Dispose()
}
