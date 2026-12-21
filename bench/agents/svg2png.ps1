# Renders an SVG to a PNG with headless Chrome, at the size in the SVG's width and height.
#   powershell -ExecutionPolicy Bypass -File bench\agents\svg2png.ps1 in.svg out.png
param([Parameter(Mandatory)][string]$In, [Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = "Stop"
$chrome = if ($env:CHROME) { $env:CHROME } else { "C:\Program Files\Google\Chrome\Application\chrome.exe" }
$in = (Resolve-Path $In).Path
$out = [IO.Path]::GetFullPath((Join-Path (Get-Location) $Out))
$svg = Get-Content -Raw $in
$m = [regex]::Match($svg, '<svg\b[^>]*>')
if (-not $m.Success) { Write-Error "no <svg> element in $In" }
$w = [regex]::Match($m.Value, '\swidth="([\d.]+)(px)?"'); $h = [regex]::Match($m.Value, '\sheight="([\d.]+)(px)?"')
if (-not $w.Success -or -not $h.Success) { Write-Error "give the <svg> element width and height in pixels" }
$W = [int][Math]::Round([double]$w.Groups[1].Value); $H = [int][Math]::Round([double]$h.Groups[1].Value)
$profile = Join-Path $env:TEMP ("svg2png-" + [guid]::NewGuid())
$args = @("--headless=new", "--disable-gpu", "--hide-scrollbars", "--no-first-run", "--no-default-browser-check", "--disable-extensions", "--force-device-scale-factor=1", "--window-size=$W,$H", "--user-data-dir=$profile", "--enable-logging=stderr", "--v=0", "--screenshot=$out", ([Uri]$in).AbsoluteUri)
$err = Join-Path $env:TEMP ("svg2png-" + [guid]::NewGuid() + ".log")
$p = Start-Process -FilePath $chrome -ArgumentList $args -Wait -PassThru -NoNewWindow -RedirectStandardError $err
Get-Content $err | Where-Object { $_ -match "CONSOLE" } | ForEach-Object { $_ }
Remove-Item $err -ErrorAction SilentlyContinue
Remove-Item -Recurse -Force $profile -ErrorAction SilentlyContinue
if (Test-Path $out) { "wrote $Out ($W x $H)" } else { Write-Error "Chrome wrote no PNG" }