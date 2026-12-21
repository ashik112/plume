#!/bin/sh
# Builds Plume from source and installs the binary and the agent skill.
#   sh tools/install.sh                     installs to ~/.local/bin
#   PREFIX=/usr/local sh tools/install.sh   installs to /usr/local/bin
#   PLUME_NO_SKILL=1 sh tools/install.sh    leaves Claude Code's skills folder alone
set -eu

here=$(cd "$(dirname "$0")/.." && pwd)
bin="${PREFIX:-$HOME/.local}/bin"

if ! command -v cargo >/dev/null 2>&1; then
    echo "plume: cargo not found. Install Rust first: https://rustup.rs" >&2
    exit 1
fi

echo "building plume (release)..."
cargo build --release --manifest-path "$here/Cargo.toml"

mkdir -p "$bin"
cp "$here/target/release/plume" "$bin/plume"
chmod +x "$bin/plume"
echo "installed $bin/plume ($("$bin/plume" version))"

case ":$PATH:" in
    *":$bin:"*) ;;
    *) echo "note: $bin is not on your PATH; add it to use 'plume' from anywhere" ;;
esac

skill="$HOME/.claude/skills/plume"
if [ "${PLUME_NO_SKILL:-}" = "1" ]; then
    echo "agent skill: copy $here/skills/plume to your agent's skills folder, e.g. $skill"
else
    mkdir -p "$skill"
    cp -r "$here/skills/plume/." "$skill/"
    echo "saved the agent skill to $skill (Claude Code finds it there; other agents: point them at SKILL.md)"
fi

cat <<EOF

Connect it to your agent:
  Claude Code:  claude mcp add --scope user plume -- $bin/plume mcp
  Codex:        codex mcp add plume -- $bin/plume mcp
Other clients (Claude Desktop, Cursor, ...), in the client's config:
  { "mcpServers": { "plume": { "command": "$bin/plume", "args": ["mcp"] } } }
More clients: docs/MCP.md
EOF