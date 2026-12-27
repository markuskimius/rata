#!/bin/sh
# Check that every install path in README.md and the book works for the
# newest release: rata's (installers, archives, Homebrew, crates.io) and,
# from 0.11.0, when rata-dev is released with rata under the same tag,
# rata-dev's (the C and C++ archives on the same GitHub release, Homebrew,
# PyPI, npm, Maven Central). Run it after every release, and after changing
# an install section or a release workflow.
#
#   scripts/check-install.sh              # the newest vX.Y.Z tag
#   scripts/check-install.sh 0.11.0       # a given version
#   scripts/check-install.sh --no-dev     # rata's checks only
#
# rata-dev is checked for 0.11.0 and later only: before that it had its
# own rmp-vX.Y.Z releases, which this script doesn't check. So until
# v0.11.0 is tagged, the default (the newest tag) checks rata alone; ask
# for 0.11.0 to see what is still missing.
#
# Needs gh (signed in) and curl. It checks downloads, not that the
# installers run; try those on the platform itself.
set -u
cd "$(dirname "$0")/.."
dev=yes
v=
for a in "$@"; do
    case "$a" in
        --no-dev) dev=no ;;
        -h|--help) sed -n '2,19s/^# \{0,1\}//p' "$0"; exit 0 ;;
        [0-9]*.[0-9]*.[0-9]*) v=$a ;;
        *) echo "usage: $0 [--no-dev] [X.Y.Z]" >&2; exit 2 ;;
    esac
done
repo=$(gh repo view --json nameWithOwner -q .nameWithOwner)
[ -n "$v" ] || v=$(git tag --list 'v[0-9]*' --sort=-version:refname | head -1 | sed 's/^v//')
fail=0
check() { # check LABEL OK? DETAIL
    if [ "$2" = ok ]; then echo "ok    $1 ($3)"; else echo "FAIL  $1 ($3)"; fail=1; fi
}
http() { curl -s -o /dev/null -w '%{http_code}' -L -A rata-check-install "$1"; }
# version_ge A B: A >= B, for X.Y.Z versions.
version_ge() { [ "$(printf '%s\n%s\n' "$1" "$2" | sort -t. -k1,1n -k2,2n -k3,3n | head -1)" = "$2" ]; }

echo "rata $v ($repo)"
latest=$(gh api "repos/$repo/releases/latest" --jq .tag_name)
if [ "$latest" = "v$v" ]; then
    check "GitHub's latest release is rata's" ok "$latest"
else
    check "GitHub's latest release is rata's" no "latest is $latest, want v$v; fix: gh release edit v$v --latest"
fi

for f in rata-installer.sh rata-installer.ps1; do
    code=$(http "https://github.com/$repo/releases/latest/download/$f")
    [ "$code" = 200 ] && r=ok || r=no
    check "README installer link $f" $r "HTTP $code"
done

for f in rata-x86_64-pc-windows-msvc.zip rata-x86_64-unknown-linux-gnu.tar.xz rata-aarch64-apple-darwin.tar.xz; do
    code=$(http "https://github.com/$repo/releases/download/v$v/$f")
    [ "$code" = 200 ] && r=ok || r=no
    check "release archive $f" $r "HTTP $code"
done

tap=$(sed -n 's/^tap = "\(.*\)"/\1/p' dist-workspace.toml)
formula_version() { # formula_version NAME
    gh api "repos/$tap/contents/Formula/$1.rb" --jq .content 2>/dev/null | base64 -d 2>/dev/null | sed -n 's/^ *version "\(.*\)"/\1/p'
}
brew=$(formula_version rata)
[ "$brew" = "$v" ] && r=ok || r=no
check "Homebrew formula rata ($tap)" $r "version ${brew:-missing}"

crate=$(curl -s -A rata-check-install https://crates.io/api/v1/crates/rata | sed -n 's/.*"max_version":"\([^"]*\)".*/\1/p')
[ "$crate" = "$v" ] && r=ok || r=no
check "crates.io (cargo install rata)" $r "max_version ${crate:-missing}"

# ---------------------------------------------------------------- rata-dev
if [ "$dev" = no ]; then
    echo "skip  rata-dev (--no-dev)"
    exit $fail
fi
if ! version_ge "$v" 0.11.0; then
    echo "skip  rata-dev (released with rata from 0.11.0; check it with: $0 0.11.0)"
    exit $fail
fi
echo "rata-dev $v"

# The C and C++ archives and their checksums, on rata's release.
assets=$(gh release view "v$v" --repo "$repo" --json assets -q '.assets[].name' 2>/dev/null)
for t in x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu x86_64-unknown-linux-musl aarch64-unknown-linux-musl \
         x86_64-apple-darwin aarch64-apple-darwin x86_64-pc-windows-msvc aarch64-pc-windows-msvc; do
    case "$t" in *windows*) f=rata-dev-$v-$t.zip ;; *) f=rata-dev-$v-$t.tar.gz ;; esac
    if printf '%s\n' "$assets" | grep -qxF "$f"; then r=ok; d="on v$v"; else r=no; d="not on v$v"; fi
    check "release archive $f" $r "$d"
done
f=rata-dev-$v-SHA256SUMS
code=$(http "https://github.com/$repo/releases/download/v$v/$f")
[ "$code" = 200 ] && r=ok || r=no
check "release checksums $f" $r "HTTP $code"
code=$(http "https://github.com/$repo/releases/download/v$v/rata-dev-$v-aarch64-apple-darwin.tar.gz")
[ "$code" = 200 ] && r=ok || r=no
check "C chapter's download link (aarch64-apple-darwin)" $r "HTTP $code"

brew=$(formula_version rata-dev)
[ "$brew" = "$v" ] && r=ok || r=no
check "Homebrew formula rata-dev ($tap)" $r "version ${brew:-missing}"

# PyPI: the sdist and a wheel for each of the 8 platforms the workflow builds.
files=$(curl -s -A rata-check-install "https://pypi.org/pypi/rata-dev/$v/json" | grep -oE '"filename": ?"[^"]+"' | sed 's/.*"\([^"]*\)"$/\1/')
if [ -z "$files" ]; then
    check "PyPI rata-dev $v (pip install rata-dev)" no "no such version"
else
    for p in manylinux_2_28_x86_64 manylinux_2_28_aarch64 musllinux_1_2_x86_64 musllinux_1_2_aarch64 \
             'macosx_[0-9_]*_x86_64' 'macosx_[0-9_]*_arm64' win_amd64 win_arm64; do
        w=$(printf '%s\n' "$files" | grep -E "^rata_dev-$v-.*abi3-.*$p.*\.whl\$" | head -1)
        [ -n "$w" ] && r=ok || r=no
        check "PyPI wheel $(printf '%s' "$p" | sed 's/\[0-9_\]\*/*/')" $r "${w:-missing}"
    done
    s=$(printf '%s\n' "$files" | grep -E "^rata_dev-$v\.tar\.gz\$" | head -1)
    [ -n "$s" ] && r=ok || r=no
    check "PyPI sdist" $r "${s:-missing}"
fi

code=$(http "https://registry.npmjs.org/rata-dev/$v")
[ "$code" = 200 ] && r=ok || r=no
check "npm rata-dev $v (npm install rata-dev)" $r "HTTP $code"

code=$(http "https://repo1.maven.org/maven2/io/github/markuskimius/rata-dev/$v/rata-dev-$v.pom")
[ "$code" = 200 ] && r=ok || r=no
check "Maven Central io.github.markuskimius:rata-dev:$v" $r "pom HTTP $code"

exit $fail
