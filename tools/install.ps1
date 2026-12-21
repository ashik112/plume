# Builds Plume from source and installs the binary on Windows.
#   powershell -ExecutionPolicy Bypass -File tools\install.ps1
#   ... -Dest C:\tools   to choose the folder (default: %USERPROFILE%\.plume\bin)
param([string]$Dest = (Join-Path $env:USERPROFILE ".plume\bin"))
$ErrorActionPreference = "Stop"

$here = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
$cargo = Get-Command cargo -ErrorAction SilentlyContinue
if (-not $cargo) {
    $guess = Join-Path $env:USERPROFILE ".cargo\bin\cargo.exe"
    if (Test-Path $guess) { $cargo = $guess } else {
        Write-Error "cargo not found. Install Rust first: https://rustup.rs"
    }
}

Write-Host "building plume (release)..."
& $cargo build --release --manifest-path (Join-Path $here "Cargo.toml")
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

New-Item -ItemType Directory -Force $Dest | Out-Null
$exe = Join-Path $Dest "plume.exe"
Copy-Item (Join-Path $here "target\release\plume.exe") $exe -Force
Write-Host "installed $exe ($(& $exe version))"

# Add the folder to the user's PATH (only this entry; nothing else is touched).
$userPath = [Environment]::GetEnvironmentVariable("Path", "User")
if (-not (($userPath -split ";") -contains $Dest)) {
    [Environment]::SetEnvironmentVariable("Path", ($userPath.TrimEnd(";") + ";" + $Dest), "User")
    Write-Host "added $Dest to your user PATH (open a new terminal to use 'plume')"
}

$exeJson = $exe.Replace("\", "\\")
Write-Host ""
Write-Host "To use Plume from an MCP client (Claude Code, Claude Desktop, ...):"
Write-Host "  claude mcp add plume -- `"$exe`" mcp"
Write-Host "or add to the client's config:"
Write-Host "  { `"mcpServers`": { `"plume`": { `"command`": `"$exeJson`", `"args`": [`"mcp`"] } } }"
Write-Host ""
Write-Host "Agent skill: copy $here\skills\plume to your agent's skills folder, e.g."
Write-Host "  Copy-Item -Recurse `"$here\skills\plume`" `"$env:USERPROFILE\.claude\skills\plume`""
