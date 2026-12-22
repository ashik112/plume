#!/bin/sh
# Installs Plume on Linux or macOS: downloads the latest release for this machine, checks it
# against the release's SHA256SUMS, puts it on your PATH and saves the agent skill.
#   curl -fsSL https://raw.githubusercontent.com/ashik112/plume/main/tools/install.sh | sh
# Options, as environment variables (put them before `sh`):
#   PREFIX=/usr/local       installs to /usr/local/bin (default: ~/.local/bin)
#   PLUME_NO_SKILL=1        leaves Claude Code's skills folder alone
#   PLUME_FROM_SOURCE=1     builds from this checkout with cargo instead (sh tools/install.sh)
set -eu

repo="ashik112/plume"
bin="${PREFIX:-$HOME/.local}/bin"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

fetch() {
    if command -v curl >/dev/null 2>&1; then curl -fsSL "$1" -o "$2"
    elif command -v wget >/dev/null 2>&1; then wget -qO "$2" "$1"
    else echo "plume: needs curl or wget" >&2; exit 1
    fi
}

if [ "${PLUME_FROM_SOURCE:-}" = "1" ]; then
    here=$(cd "$(dirname "$0")/.." && pwd)
    command -v cargo >/dev/null 2>&1 || { echo "plume: cargo not found. Install Rust first: https://rustup.rs" >&2; exit 1; }
    echo "building plume (release)..."
    cargo build --release --manifest-path "$here/Cargo.toml"
    cp "$here/target/release/plume" "$tmp/plume"
    cp "$here/skills/plume/SKILL.md" "$tmp/SKILL.md"
else
    case "$(uname -s)" in
        Linux) os=linux ;;
        Darwin) os=macos ;;
        *) echo "plume: no ready-made build for $(uname -s); build it from source: https://github.com/$repo" >&2; exit 1 ;;
    esac
    case "$(uname -m)" in
        x86_64 | amd64) arch=x86_64 ;;
        arm64 | aarch64) arch=arm64 ;;
        *) echo "plume: no ready-made build for $(uname -m); build it from source: https://github.com/$repo" >&2; exit 1 ;;
    esac
    name="plume-$os-$arch"
    echo "downloading $name..."
    fetch "https://github.com/$repo/releases/latest/download/$name" "$tmp/$name"
    fetch "https://github.com/$repo/releases/latest/download/SHA256SUMS" "$tmp/SHA256SUMS"
    (
        cd "$tmp"
        grep " $name\$" SHA256SUMS > want
        if command -v sha256sum >/dev/null 2>&1; then sha256sum -c want >/dev/null
        else shasum -a 256 -c want >/dev/null
        fi
    ) || { echo "plume: the download does not match SHA256SUMS; try again" >&2; exit 1; }
    mv "$tmp/$name" "$tmp/plume"
    chmod +x "$tmp/plume"
    # The skill from the same version as the binary.
    tag="v$("$tmp/plume" version | awk '{print $2}')"
    fetch "https://raw.githubusercontent.com/$repo/$tag/skills/plume/SKILL.md" "$tmp/SKILL.md"
fi

mkdir -p "$bin"
# Copy beside it, then move into place: a plume that is running (an agent's MCP server) keeps
# its old file until it restarts, where copying over it fails ("Text file busy") or kills it.
cp "$tmp/plume" "$bin/plume.new"
chmod +x "$bin/plume.new"
mv -f "$bin/plume.new" "$bin/plume"
echo "installed $bin/plume ($("$bin/plume" version))"

case ":$PATH:" in
    *":$bin:"*) ;;
    *) echo "note: $bin is not on your PATH; add it to use 'plume' from anywhere" ;;
esac

skill="$HOME/.claude/skills/plume"
if [ "${PLUME_NO_SKILL:-}" = "1" ]; then
    echo "agent skill: not saved (PLUME_NO_SKILL=1); it is skills/plume/SKILL.md in the repo"
else
    mkdir -p "$skill"
    cp "$tmp/SKILL.md" "$skill/SKILL.md"
    echo "saved the agent skill to $skill (Claude Code finds it there; other agents: point them at SKILL.md)"
fi

cat <<EOF

Connect it to your agent:
  Claude Code:  claude mcp add --scope user plume -- $bin/plume mcp
  Codex:        codex mcp add plume -- $bin/plume mcp
Other clients (Claude Desktop, Cursor, ...), in the client's config:
  { "mcpServers": { "plume": { "command": "$bin/plume", "args": ["mcp"] } } }
More clients: https://github.com/$repo/blob/main/docs/MCP.md
EOF
