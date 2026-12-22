#!/usr/bin/env bash
# Fetch only the five pinned base commits into temporary bare repositories.
set -euo pipefail
cd "$(dirname "$0")/kit"
sha256sum --quiet -c SHA256SUMS
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
while read -r project base branch tip tree fmt; do
    [[ "$project" == project ]] && continue
    git init -q --bare --object-format="$fmt" "$tmp/$project"
    git -C "$tmp/$project" fetch --quiet --depth=1 "https://github.com/CC-David-CC/$project.git" "$base"
done < revisions.tsv
# Let the verifier's temporary repos see shallow boundaries as well as objects.
python3 -IB verify-shallow.py "$tmp"
