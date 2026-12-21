# Builds Plume from source and installs the binary on Windows.
#   powershell -ExecutionPolicy Bypass -File tools\install.ps1
#   ... -Dest C:\tools   to choose the folder (default: %USERPROFILE%\.plume\bin)
#   ... -NoSkill         to leave Claude Code's skills folder alone
param([string]$Dest = (Join-Path $env:USERPROFILE ".plume\bin"), [switch]$NoSkill)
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
Write-Host "Connect it to your agent:"
Write-Host "  Claude Code:  claude mcp add --scope user plume -- `"$exe`" mcp"
Write-Host "  Codex:        codex mcp add plume -- `"$exe`" mcp"
Write-Host "Other clients (Claude Desktop, Cursor, ...), in the client's config:"
Write-Host "  { `"mcpServers`": { `"plume`": { `"command`": `"$exeJson`", `"args`": [`"mcp`"] } } }"
Write-Host ""
$skill = Join-Path $env:USERPROFILE ".claude\skills\plume"
if ($NoSkill) {
    Write-Host "Agent skill: copy $here\skills\plume to your agent's skills folder, e.g. $skill"
} else {
    New-Item -ItemType Directory -Force $skill | Out-Null
    Copy-Item (Join-Path $here "skills\plume\*") $skill -Recurse -Force
    Write-Host "saved the agent skill to $skill (Claude Code finds it there; other agents: point them at SKILL.md)"
}
