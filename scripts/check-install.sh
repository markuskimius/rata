#!/bin/sh
# Check that every install path in README.md works for the newest rata
# release: run it after any release (rata vX.Y.Z or RMP rmp-vX.Y.Z) and
# after changing the README's install section or the release workflows.
#
#   scripts/check-install.sh            # the newest vX.Y.Z tag
#   scripts/check-install.sh 0.9.0      # a given version
#
# Needs gh (signed in) and curl. It checks downloads, not that the
# installers run; try those on the platform itself.
set -u
cd "$(dirname "$0")/.."
repo=$(gh repo view --json nameWithOwner -q .nameWithOwner)
v=${1:-$(git tag --list 'v[0-9]*' --sort=-version:refname | head -1 | sed 's/^v//')}
fail=0
check() { # check LABEL OK? DETAIL
    if [ "$2" = ok ]; then echo "ok    $1 ($3)"; else echo "FAIL  $1 ($3)"; fail=1; fi
}

latest=$(gh api "repos/$repo/releases/latest" --jq .tag_name)
if [ "$latest" = "v$v" ]; then
    check "GitHub's latest release is rata's" ok "$latest"
else
    check "GitHub's latest release is rata's" no "latest is $latest, want v$v; fix: gh release edit v$v --latest"
fi

for f in rata-installer.sh rata-installer.ps1; do
    code=$(curl -s -o /dev/null -w '%{http_code}' -L "https://github.com/$repo/releases/latest/download/$f")
    [ "$code" = 200 ] && r=ok || r=no
    check "README installer link $f" $r "HTTP $code"
done

for f in rata-x86_64-pc-windows-msvc.zip rata-x86_64-unknown-linux-gnu.tar.xz rata-aarch64-apple-darwin.tar.xz; do
    code=$(curl -s -o /dev/null -w '%{http_code}' -L "https://github.com/$repo/releases/download/v$v/$f")
    [ "$code" = 200 ] && r=ok || r=no
    check "release archive $f" $r "HTTP $code"
done

tap=$(sed -n 's/^tap = "\(.*\)"/\1/p' dist-workspace.toml)
brew=$(gh api "repos/$tap/contents/Formula/rata.rb" --jq .content 2>/dev/null | base64 -d 2>/dev/null | sed -n 's/^ *version "\(.*\)"/\1/p')
[ "$brew" = "$v" ] && r=ok || r=no
check "Homebrew formula ($tap)" $r "version ${brew:-missing}"

crate=$(curl -s -A "rata-check-install" https://crates.io/api/v1/crates/rata | sed -n 's/.*"max_version":"\([^"]*\)".*/\1/p')
[ "$crate" = "$v" ] && r=ok || r=no
check "crates.io (cargo install rata)" $r "max_version ${crate:-missing}"

exit $fail
