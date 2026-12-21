# Renders a p5.js sketch (global mode, createCanvas(W, H) in setup) to a PNG with headless Chrome.
#   powershell -ExecutionPolicy Bypass -File bench\agents\p5png.ps1 sketch.js out.png
param([Parameter(Mandatory)][string]$In, [Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = "Stop"
$chrome = if ($env:CHROME) { $env:CHROME } else { "C:\Program Files\Google\Chrome\Application\chrome.exe" }
$p5 = if ($env:P5) { $env:P5 } else { "D:\Work\personal\_ref\p5-pkg\node_modules\p5\lib\p5.min.js" }
$in = (Resolve-Path $In).Path
$out = [IO.Path]::GetFullPath((Join-Path (Get-Location) $Out))
$m = [regex]::Match((Get-Content -Raw $in), 'createCanvas\(\s*(\d+)\s*,\s*(\d+)')
if (-not $m.Success) { Write-Error "no createCanvas(W, H) with numbers in $In" }
$W = $m.Groups[1].Value; $H = $m.Groups[2].Value
$html = [IO.Path]::ChangeExtension($out, ".html")
$page = "<!doctype html><html><head><meta charset=`"utf-8`"><style>html,body{margin:0;padding:0;overflow:hidden;background:#fff}</style><script src=`"$(([Uri]$p5).AbsoluteUri)`"></script></head><body><script src=`"$(([Uri]$in).AbsoluteUri)`"></script></body></html>"
[IO.File]::WriteAllText($html, $page)
$profile = Join-Path $env:TEMP ("p5png-" + [guid]::NewGuid())
$err = Join-Path $env:TEMP ("p5png-" + [guid]::NewGuid() + ".log")
$cargs = @("--headless=new", "--disable-gpu", "--hide-scrollbars", "--no-first-run", "--no-default-browser-check", "--disable-extensions", "--force-device-scale-factor=1", "--window-size=$W,$H", "--user-data-dir=$profile", "--enable-logging=stderr", "--v=0", "--virtual-time-budget=5000", "--screenshot=$out", ([Uri]$html).AbsoluteUri)
Start-Process -FilePath $chrome -ArgumentList $cargs -Wait -NoNewWindow -RedirectStandardError $err | Out-Null
Get-Content $err | Where-Object { $_ -match "CONSOLE|Uncaught" -and $_ -notmatch "translation|\.json' from origin" } | ForEach-Object { $_ }
Remove-Item $err, $html -ErrorAction SilentlyContinue
Remove-Item -Recurse -Force $profile -ErrorAction SilentlyContinue
if (Test-Path $out) { "wrote $Out ($W x $H)" } else { Write-Error "Chrome wrote no PNG" }
