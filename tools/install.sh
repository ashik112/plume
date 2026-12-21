#!/bin/sh
# Builds Plume from source and installs the binary.
#   sh tools/install.sh            installs to ~/.local/bin
#   PREFIX=/usr/local sh tools/install.sh   installs to /usr/local/bin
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

cat <<EOF

To use Plume from an MCP client (Claude Code, Claude Desktop, ...):
  claude mcp add plume -- $bin/plume mcp
or add to the client's config:
  { "mcpServers": { "plume": { "command": "$bin/plume", "args": ["mcp"] } } }

Agent skill: copy $here/skills/plume to your agent's skills folder, e.g.
  mkdir -p ~/.claude/skills && cp -r "$here/skills/plume" ~/.claude/skills/
EOF
