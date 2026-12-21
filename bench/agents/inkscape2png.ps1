# Renders an SVG to a PNG with Inkscape 1.4, at the SVG's own size, on white.
#   powershell -ExecutionPolicy Bypass -File bench\agents\inkscape2png.ps1 in.svg out.png
param([Parameter(Mandatory)][string]$In, [Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = "Continue"
$ink = if ($env:INKSCAPE) { $env:INKSCAPE } else { "D:\Work\personal\_ref\inkscape\PFiles64\Inkscape\bin\inkscape.com" }
$in = (Resolve-Path $In).Path
$out = [IO.Path]::GetFullPath((Join-Path (Get-Location) $Out))
& $ink $in --export-type=png "--export-filename=$out" --export-background=white --export-background-opacity=1 2>&1 | ForEach-Object { "$_" } | Where-Object { $_ -match "(?i)error|warning|critical" -and $_ -notmatch "(?i)gtk|dbus|fontconfig" }
if (Test-Path $out) { "wrote $Out" } else { Write-Error "Inkscape wrote no PNG" }
