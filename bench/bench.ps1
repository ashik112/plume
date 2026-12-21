# Times every example: checking alone, then checking plus rendering. Best of N runs, as
# reported by plume itself (elapsed_ms).
#   pwsh bench/bench.ps1 [-Runs 3] [-Plume path\to\plume.exe]
param([int]$Runs = 3, [string]$Plume = "")
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
if (-not $Plume) { $Plume = Join-Path $root "target\release\plume.exe" }
if (-not (Test-Path $Plume)) { Write-Error "build first: cargo build --release" }
$tmp = Join-Path ([IO.Path]::GetTempPath()) "plume-bench"
New-Item -ItemType Directory -Force $tmp | Out-Null

"| example | parts | check (ms) | check + render (ms) | output |"
"|---|---:|---:|---:|---|"
foreach ($f in Get-ChildItem (Join-Path $root "examples\*.plume") | Sort-Object Name) {
    $best1 = [double]::MaxValue; $best2 = [double]::MaxValue; $parts = 0; $px = ""
    $first = & $Plume eval --json $f.FullName | ConvertFrom-Json
    $ext = if ($first.frames) { "gif" } else { "png" }
    $out = Join-Path $tmp ($f.BaseName + "." + $ext)
    for ($k = 0; $k -lt $Runs; $k++) {
        $a = & $Plume eval --json $f.FullName | ConvertFrom-Json
        $b = & $Plume eval --json --out $out $f.FullName | ConvertFrom-Json
        $best1 = [Math]::Min($best1, $a.elapsed_ms); $best2 = [Math]::Min($best2, $b.elapsed_ms)
        $parts = ($a.parts.PSObject.Properties | Measure-Object).Count; $px = ($b.pixels -join "x")
    }
    "| $($f.BaseName) | $parts | $best1 | $best2 | $px $ext |"
}
