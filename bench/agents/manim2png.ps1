# Renders a Manim scene (a class named Task) to one PNG of W x H pixels.
#   powershell -ExecutionPolicy Bypass -File bench\agents\manim2png.ps1 scene.py out.png 640 720
param([Parameter(Mandatory)][string]$In, [Parameter(Mandatory)][string]$Out, [int]$Width = 640, [int]$Height = 720)
$ErrorActionPreference = "Stop"
$py = if ($env:MANIM_PY) { $env:MANIM_PY } else { "D:\Work\personal\_ref\manim-venv\Scripts\python.exe" }
$in = (Resolve-Path $In).Path
$out = [IO.Path]::GetFullPath((Join-Path (Get-Location) $Out))
$media = Join-Path $env:TEMP ("manim2png-" + [guid]::NewGuid())
& $py -m manim render -s -r "$Width,$Height" --format png --disable_caching -v WARNING --media_dir $media -o picture $in Task
$png = Get-ChildItem -Recurse -Filter "picture*.png" $media -ErrorAction SilentlyContinue | Select-Object -First 1
if ($png) {
    Copy-Item $png.FullName $out -Force
    Remove-Item -Recurse -Force $media
    "wrote $Out ($Width x $Height)"
} else {
    Remove-Item -Recurse -Force $media -ErrorAction SilentlyContinue
    Write-Error "Manim wrote no PNG"
}
