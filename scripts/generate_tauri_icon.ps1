$ErrorActionPreference = 'Stop'
$workspace = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$iconDirectory = [System.IO.Path]::GetFullPath((Join-Path $workspace 'editor\src-tauri\icons'))
if (-not $iconDirectory.StartsWith($workspace + [System.IO.Path]::DirectorySeparatorChar, [System.StringComparison]::OrdinalIgnoreCase)) {
    throw 'Icon destination escaped the workspace'
}
New-Item -ItemType Directory -Path $iconDirectory -Force | Out-Null

Add-Type -AssemblyName System.Drawing
$bitmap = New-Object System.Drawing.Bitmap 256, 256
$graphics = [System.Drawing.Graphics]::FromImage($bitmap)
$graphics.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
$graphics.Clear([System.Drawing.Color]::FromArgb(17, 21, 27))
$brush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
    (New-Object System.Drawing.Rectangle 20, 20, 216, 216),
    [System.Drawing.Color]::FromArgb(255, 193, 92),
    [System.Drawing.Color]::FromArgb(223, 116, 37),
    45.0
)
$graphics.FillEllipse($brush, 20, 20, 216, 216)
$font = New-Object System.Drawing.Font('Segoe UI', 132, [System.Drawing.FontStyle]::Bold, [System.Drawing.GraphicsUnit]::Pixel)
$textBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(23, 18, 12))
$format = New-Object System.Drawing.StringFormat
$format.Alignment = [System.Drawing.StringAlignment]::Center
$format.LineAlignment = [System.Drawing.StringAlignment]::Center
$graphics.DrawString('A', $font, $textBrush, (New-Object System.Drawing.RectangleF 0, 0, 256, 246), $format)

$pngStream = New-Object System.IO.MemoryStream
$bitmap.Save($pngStream, [System.Drawing.Imaging.ImageFormat]::Png)
$png = $pngStream.ToArray()
$icoStream = New-Object System.IO.MemoryStream
$writer = New-Object System.IO.BinaryWriter($icoStream)
$writer.Write([UInt16]0)
$writer.Write([UInt16]1)
$writer.Write([UInt16]1)
$writer.Write([Byte]0)
$writer.Write([Byte]0)
$writer.Write([Byte]0)
$writer.Write([Byte]0)
$writer.Write([UInt16]1)
$writer.Write([UInt16]32)
$writer.Write([UInt32]$png.Length)
$writer.Write([UInt32]22)
$writer.Write($png)
$writer.Flush()
[System.IO.File]::WriteAllBytes((Join-Path $iconDirectory 'icon.ico'), $icoStream.ToArray())

$writer.Dispose()
$icoStream.Dispose()
$pngStream.Dispose()
$textBrush.Dispose()
$font.Dispose()
$brush.Dispose()
$graphics.Dispose()
$bitmap.Dispose()
Write-Output "Generated $iconDirectory\icon.ico"
