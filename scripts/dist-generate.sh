#!/bin/sh
# Regenerate .github/workflows/release.yml with dist, then patch its
# output:
#   1. It writes `uses: $/.github/workflows/...` for custom publish jobs;
#      GitHub needs `./`.
#   2. It grants custom publish jobs only id-token and packages; checkout
#      also needs `contents: read`.
#   3. It uses actions/checkout@v6; the other workflows use v7 (Dependabot
#      can't update this file, since a regeneration would undo it).
# dist-workspace.toml sets allow-dirty = ["ci"] so dist's CI checks accept
# the patched file. With that set, `dist generate` skips the workflow, so it
# is hidden for the duration of the run.
set -eu
cd "$(dirname "$0")/.."
cfg=dist-workspace.toml
cp "$cfg" "$cfg.orig"
trap 'mv "$cfg.orig" "$cfg"' EXIT
perl -ni -e 'print unless /^allow-dirty\s*=/' "$cfg"
dist generate
f=.github/workflows/release.yml
perl -pi \
    -e 's{uses: \$/\.github/workflows/}{uses: ./.github/workflows/};' \
    -e 's{^(      )"id-token": "write"$}{$1"contents": "read"\n$1"id-token": "write"};' \
    -e 's{uses: actions/checkout\@v6$}{uses: actions/checkout\@v7};' \
    "$f"
if grep -q 'uses: \$/' "$f"; then
    echo "error: unpatched custom job path in $f" >&2
    exit 1
fi
if grep -q 'actions/checkout@v[0-6]$' "$f"; then
    echo "error: dist now writes another actions/checkout version; update the patch" >&2
    exit 1
fi
echo "patched $f"
