#!/bin/sh
# Times every example: checking alone, then checking plus rendering. Best of N runs, as
# reported by plume itself (elapsed_ms).   sh bench/bench.sh [runs]
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
plume="${PLUME:-$root/target/release/plume}"
runs="${1:-3}"
[ -x "$plume" ] || { echo "build first: cargo build --release" >&2; exit 1; }
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

ms() { sed -n 's/.*"elapsed_ms":\([0-9.]*\).*/\1/p'; }
echo "| example | check (ms) | check + render (ms) |"
echo "|---|---:|---:|"
for f in "$root"/examples/*.plume; do
    name=$(basename "$f" .plume)
    ext=png
    if "$plume" eval --json "$f" | grep -q '"frames"'; then ext=gif; fi
    best1=; best2=
    i=0
    while [ "$i" -lt "$runs" ]; do
        a=$("$plume" eval --json "$f" | ms)
        b=$("$plume" eval --json --out "$tmp/$name.$ext" "$f" | ms)
        best1=$(printf '%s\n%s\n' "${best1:-$a}" "$a" | sort -g | head -1)
        best2=$(printf '%s\n%s\n' "${best2:-$b}" "$b" | sort -g | head -1)
        i=$((i + 1))
    done
    echo "| $name | $best1 | $best2 |"
done
