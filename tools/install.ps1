# Installs Plume on Windows: downloads the latest release, checks it against the release's
# SHA256SUMS, puts it on your PATH and saves the agent skill.
#   irm https://raw.githubusercontent.com/ashik112/plume/main/tools/install.ps1 | iex
# Options, as environment variables (set them first, e.g. $env:PLUME_DEST = "C:\tools"):
#   PLUME_DEST          the folder for plume.exe (default: %USERPROFILE%\.plume\bin)
#   PLUME_NO_SKILL=1    leaves Claude Code's skills folder alone
#   PLUME_FROM_SOURCE=1 builds from this checkout with cargo instead
#                       (powershell -ExecutionPolicy Bypass -File tools\install.ps1)
$ErrorActionPreference = 'Stop'
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
$repo = 'ashik112/plume'
$dest = if ($env:PLUME_DEST) { $env:PLUME_DEST } else { Join-Path $env:USERPROFILE '.plume\bin' }
$tmp = Join-Path $env:TEMP ("plume-" + [IO.Path]::GetRandomFileName())
New-Item -ItemType Directory -Force $tmp | Out-Null

try {
    if ($env:PLUME_FROM_SOURCE -eq '1') {
        $here = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
        $cargo = Get-Command cargo -ErrorAction SilentlyContinue
        if (-not $cargo) {
            $guess = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
            if (Test-Path $guess) { $cargo = $guess } else { throw 'cargo not found. Install Rust first: https://rustup.rs' }
        }
        Write-Host 'building plume (release)...'
        & $cargo build --release --manifest-path (Join-Path $here 'Cargo.toml')
        if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
        Copy-Item (Join-Path $here 'target\release\plume.exe') (Join-Path $tmp 'plume.exe')
        Copy-Item (Join-Path $here 'skills\plume\SKILL.md') (Join-Path $tmp 'SKILL.md')
    } else {
        $name = 'plume-windows-x86_64.exe'
        $base = "https://github.com/$repo/releases/latest/download"
        Write-Host "downloading $name..."
        Invoke-WebRequest -UseBasicParsing -Uri "$base/$name" -OutFile (Join-Path $tmp $name)
        Invoke-WebRequest -UseBasicParsing -Uri "$base/SHA256SUMS" -OutFile (Join-Path $tmp 'SHA256SUMS')
        $line = Get-Content (Join-Path $tmp 'SHA256SUMS') | Where-Object { $_ -match "\s$([regex]::Escape($name))$" } | Select-Object -First 1
        $want = if ($line) { ($line -split '\s+')[0] } else { '' }
        $got = (Get-FileHash (Join-Path $tmp $name) -Algorithm SHA256).Hash
        if (-not $want -or $got -ne $want.ToUpper()) { throw 'the download does not match SHA256SUMS; try again' }
        Move-Item (Join-Path $tmp $name) (Join-Path $tmp 'plume.exe')
        # The skill from the same version as the binary.
        $tag = 'v' + ((& (Join-Path $tmp 'plume.exe') version) -split ' ')[1]
        Invoke-WebRequest -UseBasicParsing -Uri "https://raw.githubusercontent.com/$repo/$tag/skills/plume/SKILL.md" -OutFile (Join-Path $tmp 'SKILL.md')
    }

    New-Item -ItemType Directory -Force $dest | Out-Null
    $exe = Join-Path $dest 'plume.exe'
    # Old copies an earlier update set aside while they ran: delete the ones no longer running.
    Get-ChildItem $dest -Filter 'plume-*.old.exe' -ErrorAction SilentlyContinue | ForEach-Object {
        Remove-Item $_.FullName -Force -ErrorAction SilentlyContinue
    }
    $running = $false
    if (Test-Path $exe) {
        try {
            Remove-Item $exe -Force -ErrorAction Stop
        } catch {
            # Windows will not replace a program that is running (an agent's MCP server), but it
            # lets it be renamed: that copy keeps running until the agent restarts, and the next
            # update deletes it.
            $ver = try { ((& $exe version) -split ' ')[1] } catch { 'old' }
            $old = Join-Path $dest "plume-$ver.old.exe"
            if (Test-Path $old) { $old = Join-Path $dest ("plume-$ver-" + [IO.Path]::GetRandomFileName().Split('.')[0] + '.old.exe') }
            Move-Item $exe $old
            $running = $true
        }
    }
    Copy-Item (Join-Path $tmp 'plume.exe') $exe -Force
    Write-Host "installed $exe ($(& $exe version))"
    if ($running) {
        Write-Host 'the old plume was still running (an MCP server): restart your agent, or Reconnect plume in /mcp, to use the new one'
    }

    # Add the folder to the user's PATH (only this entry; nothing else is touched).
    $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
    $entries = @($userPath -split ';' | Where-Object { $_ })
    if (-not ($entries | Where-Object { [Environment]::ExpandEnvironmentVariables($_).TrimEnd('\') -eq $dest.TrimEnd('\') })) {
        [Environment]::SetEnvironmentVariable('Path', (($entries + $dest) -join ';'), 'User')
        Write-Host "added $dest to your user PATH (open a new terminal to use 'plume')"
    }

    $skill = Join-Path $env:USERPROFILE '.claude\skills\plume'
    if ($env:PLUME_NO_SKILL -eq '1') {
        Write-Host 'agent skill: not saved (PLUME_NO_SKILL=1); it is skills/plume/SKILL.md in the repo'
    } else {
        New-Item -ItemType Directory -Force $skill | Out-Null
        Copy-Item (Join-Path $tmp 'SKILL.md') (Join-Path $skill 'SKILL.md') -Force
        Write-Host "saved the agent skill to $skill (Claude Code finds it there; other agents: point them at SKILL.md)"
    }

    $exeJson = $exe.Replace('\', '\\')
    Write-Host ''
    Write-Host 'Connect it to your agent:'
    Write-Host "  Claude Code:  claude mcp add --scope user plume -- `"$exe`" mcp"
    Write-Host "  Codex:        codex mcp add plume -- `"$exe`" mcp"
    Write-Host "Other clients (Claude Desktop, Cursor, ...), in the client's config:"
    Write-Host "  { `"mcpServers`": { `"plume`": { `"command`": `"$exeJson`", `"args`": [`"mcp`"] } } }"
    Write-Host "More clients: https://github.com/$repo/blob/main/docs/MCP.md"
} finally {
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}
