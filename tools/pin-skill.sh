#!/bin/sh
# Writes a release's version and SHA-256 sums into skills/plume/SKILL.md, which asks users to
# install that exact release. The release workflow runs it; by hand:
#   sh tools/pin-skill.sh 1.2.3 path/to/SHA256SUMS
set -eu

ver="$1"
sums="$2"
skill="$(cd "$(dirname "$0")/.." && pwd)/skills/plume/SKILL.md"
tmp=$(mktemp)
trap 'rm -f "$tmp"' EXIT

awk -v ver="$ver" '
    function die(msg) { print "pin-skill: " msg > "/dev/stderr"; bad = 1; exit 1 }
    NR == FNR { sum[$2] = $1; next }
    # A table row: | `plume-linux-x86_64` | `<sha256>` |
    # A SHA-256 is 256 bits, so 64 hex digits (FIPS 180-4).
    /^\| `plume-/ {
        split($0, part, "`")
        name = part[2]
        if (sum[name] !~ /^[0-9a-f]+$/ || length(sum[name]) != 64) die("no SHA-256 for " name)
        print "| `" name "` | `" sum[name] "` |"
        rows++
        next
    }
    {
        pins += gsub(/Plume [0-9]+\.[0-9]+\.[0-9]+/, "Plume " ver)
        pins += gsub(/releases\/tag\/v[0-9]+\.[0-9]+\.[0-9]+/, "releases/tag/v" ver)
        pins += gsub(/blob\/v[0-9]+\.[0-9]+\.[0-9]+/, "blob/v" ver)
        print
    }
    END {
        if (bad) exit 1
        for (name in sum) if (name ~ /^plume-/) builds++
        if (!rows || rows != builds) die("the table has " rows + 0 " files, the release " builds + 0)
        if (!pins) die("no version found in SKILL.md")
    }
' "$sums" "$skill" > "$tmp"
cat "$tmp" > "$skill"
echo "pinned $skill to $ver"
