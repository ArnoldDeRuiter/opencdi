#!/bin/sh
# Fetch the SingleStepTests 68000 vectors (MIT) into local/singlestep-68000 (git-excluded).
set -eu
dest="${1:-$(dirname "$0")/../../../local/singlestep-68000}"
mkdir -p "$dest"
api="https://api.github.com/repos/SingleStepTests/680x0/contents/68000/v1"
base="https://raw.githubusercontent.com/SingleStepTests/680x0/main/68000/v1"
for f in $(curl -s "$api" | grep -o '"name": *"[^"]*\.json\.gz"' | sed 's/.*"\([^"]*\)"$/\1/'); do
    out="$dest/${f%.gz}"
    [ -f "$out" ] || { echo "fetch $f"; curl -sL "$base/$f" | gunzip > "$out"; }
done
echo "done: $(ls "$dest" | wc -l) files in $dest"
