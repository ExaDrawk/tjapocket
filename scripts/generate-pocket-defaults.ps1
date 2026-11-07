<#
.SYNOPSIS
Draws the shared NamePlate fallback module that ships with TJA Pocket.

The release bundle used to carry OpenTaiko's SimpleStyle nameplate textures.
They have no documented redistribution permission, so the module is redrawn here
in Pocket Simple's flat language: one white plate with the shared ink outline and
transparent overlay cells. Sizes match the module contract exactly
(330x81 plates, 331x49 title cell) so every skin that falls back to it keeps its
configured offsets and scale.

    powershell -File scripts/generate-pocket-defaults.ps1
#>
[CmdletBinding()]
param([string]$RepositoryRoot)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

if (-not $RepositoryRoot) {
    $scriptDirectory = if ($PSScriptRoot) { $PSScriptRoot } else { Split-Path -Parent $MyInvocation.MyCommand.Definition }
    $RepositoryRoot = (Resolve-Path (Join-Path $scriptDirectory '..')).Path
}

$destination = Join-Path $RepositoryRoot 'app/src/main/assets/pocket-defaults'
$ink = [System.Drawing.ColorTranslator]::FromHtml('#193544')

function New-RoundedPath {
    param([float]$Left, [float]$Top, [float]$Right, [float]$Bottom, [float]$Radius)
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $diameter = $Radius * 2
    $path.AddArc($Left, $Top, $diameter, $diameter, 180, 90)
    $path.AddArc($Right - $diameter, $Top, $diameter, $diameter, 270, 90)
    $path.AddArc($Right - $diameter, $Bottom - $diameter, $diameter, $diameter, 0, 90)
    $path.AddArc($Left, $Bottom - $diameter, $diameter, $diameter, 90, 90)
    $path.CloseFigure()
    return $path
}

function New-Canvas {
    param([int]$Width, [int]$Height)
    $bitmap = New-Object System.Drawing.Bitmap($Width, $Height, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $graphics.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    return @{ Bitmap = $bitmap; Graphics = $graphics }
}

function Save-Canvas {
    param($Canvas, [string]$RelativePath)
    $target = Join-Path $destination $RelativePath
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $target) | Out-Null
    $Canvas.Graphics.Dispose()
    $Canvas.Bitmap.Save($target, [System.Drawing.Imaging.ImageFormat]::Png)
    $Canvas.Bitmap.Dispose()
    Write-Output "wrote $RelativePath $($Canvas.Bitmap.Width)x$($Canvas.Bitmap.Height)"
}

function New-Plate {
    param([int]$Width, [int]$Height, [string]$RelativePath)
    $canvas = New-Canvas -Width $Width -Height $Height
    $path = New-RoundedPath 2 2 ($Width - 3) ($Height - 3) 16
    $fill = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::White)
    $pen = New-Object System.Drawing.Pen $ink, 3
    $pen.LineJoin = [System.Drawing.Drawing2D.LineJoin]::Round
    $canvas.Graphics.FillPath($fill, $path)
    $canvas.Graphics.DrawPath($pen, $path)
    $fill.Dispose(); $pen.Dispose(); $path.Dispose()
    Save-Canvas $canvas $RelativePath
}

function New-EmptyCell {
    param([int]$Width, [int]$Height, [string]$RelativePath)
    $canvas = New-Canvas -Width $Width -Height $Height
    Save-Canvas $canvas $RelativePath
}

# The module is drawn in Pocket Simple's default language: a single plate plus
# transparent overlay cells. A skin that provides its own module still wins.
New-Plate 330 81 'Modules/NamePlate/Textures/Base.png'
New-EmptyCell 330 81 'Modules/NamePlate/Textures/1P.png'
New-EmptyCell 330 81 'Modules/NamePlate/Textures/Dan_Base.png'
New-EmptyCell 330 81 'Modules/NamePlate/Textures/Dan_Clear.png'
New-EmptyCell 331 49 'Modules/NamePlate/Textures/Title/0/0.png'

# Offsets are the shared module geometry every installed skin was laid out
# against. They are plain numbers; the artwork above is the only drawn content.
$configuration = @'
;TJA Pocket shared NamePlate module.
;
;Skins that ship no Modules/NamePlate of their own fall back to this module.
;The offsets and font sizes keep the layout the bundled and imported skins were
;authored against, so switching to the fallback does not move their text.

NamePlate_Title_Offset=186,33
NamePlate_Dan_Offset=103,66
NamePlate_Name_Offset_Normal=181,54
NamePlate_Name_Offset_WithTitle=181,66
NamePlate_Name_Offset_Full=216,66
NamePlate_Font_Name_Size_Normal=22
NamePlate_Font_Name_Size_WithTitle=18
NamePlate_Font_Title_Size=16
NamePlate_Font_Dan_Size=18
'@
Set-Content -LiteralPath (Join-Path $destination 'NamePlateConfig.ini') -Value $configuration -Encoding ASCII
Write-Output 'wrote NamePlateConfig.ini'
