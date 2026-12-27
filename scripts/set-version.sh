#!/bin/sh
# Set the version of rata and of rata-dev, which are released together, with
# one version and one tag vX.Y.Z:
#
#   scripts/set-version.sh 0.11.0
#
# It sets:
# - rata: Cargo.toml and Cargo.lock;
# - rata-dev for C and C++ (dev/c): Cargo.toml, Cargo.lock, and
#   include/rata.h's version macros (dev/c/tests/header.rs checks them);
# - for Python (dev/python): pyproject.toml, and Cargo.toml and Cargo.lock
#   (the native module, whose version rata.version() reports);
# - for Node (dev/js): package.json, and Cargo.toml and Cargo.lock (the
#   addon, whose version the package's `version` reports);
# - for Java (dev/java): pom.xml (the project's own <version>), Rata.VERSION,
#   native/Cargo.toml and native/Cargo.lock (the JNI library), and the
#   README's Maven and Gradle lines;
# - the book's version strings: the Rust chapters' `rata = { version = "X.Y" }`
#   (and src/lib.rs's), `rata --version` and other output of rata's that
#   shows the version being replaced,
#   the C and C++ `monitor_status --version` output, the Python and
#   JavaScript chapters' pins and version checks, and the Java chapters'
#   Maven, Gradle, and jar commands.
#
# dev-publish.yml (rata-dev) refuses a tag that differs from any of the
# packages' versions; release.yml (rata) refuses one that differs from
# Cargo.toml's. Running it again with the same version changes nothing.
# The CHANGELOG is yours to edit (CLAUDE.md, "Releasing").
set -eu
v=${1:-}
if ! printf '%s\n' "$v" | grep -Eq '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$'; then
    echo "usage: $0 X.Y.Z" >&2
    exit 2
fi
IFS=. read -r major minor patch <<EOF
$v
EOF
cd "$(dirname "$0")/.."
# The version being replaced: the book's examples of rata's output that show
# it are updated.
old=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

# Rewrite a file through a command (`edit FILE CMD ARGS...`, the command
# reading the file and printing the new text); the file is replaced only if
# it changes, so a second run touches nothing (and cargo rebuilds nothing).
edit() {
    f=$1
    shift
    "$@" < "$f" > "$f.tmp"
    if cmp -s "$f" "$f.tmp"; then rm "$f.tmp"; else mv "$f.tmp" "$f"; echo "updated $f"; fi
}
# The package's own version: the first line `version = "..."` (in [package]).
cargo_version() {
    edit "$1" awk -v v="$v" '!done && /^version = "/ { print "version = \"" v "\""; done = 1; next } { print }'
}
# Update a Cargo.lock for the new versions of path packages (no network).
cargo_lock() { # cargo_lock DIR PACKAGE...
    d=$1
    shift
    args=""
    for p in "$@"; do args="$args -p $p"; done
    before=$(cksum < "$d/Cargo.lock")
    # shellcheck disable=SC2086
    (cd "$d" && cargo update --offline $args > /dev/null 2>&1) || (cd "$d" && cargo update $args)
    [ "$before" = "$(cksum < "$d/Cargo.lock")" ] || echo "updated $d/Cargo.lock"
}

# rata.
cargo_version Cargo.toml
cargo_lock . rata

# rata-dev for C and C++.
cargo_version dev/c/Cargo.toml
edit dev/c/include/rata.h sed "s/^#define RATA_VERSION_MAJOR .*/#define RATA_VERSION_MAJOR $major/; s/^#define RATA_VERSION_MINOR .*/#define RATA_VERSION_MINOR $minor/; s/^#define RATA_VERSION_PATCH .*/#define RATA_VERSION_PATCH $patch/; s/^#define RATA_VERSION_STRING .*/#define RATA_VERSION_STRING \"$v\"/"
cargo_lock dev/c rata rata-dev-c

# rata-dev for Python.
edit dev/python/pyproject.toml sed "s/^version = \".*\"/version = \"$v\"/"
cargo_version dev/python/Cargo.toml
cargo_lock dev/python rata rata-dev-python

# rata-dev for Node.
edit dev/js/package.json sed "s/^  \"version\": \".*\",/  \"version\": \"$v\",/"
cargo_version dev/js/Cargo.toml
cargo_lock dev/js rata rata-dev-js

# rata-dev for Java: pom.xml's own <version> is the first one indented by
# two spaces (InstallTest finds it the same way).
edit dev/java/pom.xml awk -v v="$v" '!done && /^  <version>.*<\/version>/ { print "  <version>" v "</version>"; done = 1; next } { print }'
edit dev/java/src/main/java/io/github/markuskimius/rata/Rata.java sed "s/^    private static final String VERSION_TEXT = \".*\";/    private static final String VERSION_TEXT = \"$v\";/"
cargo_version dev/java/native/Cargo.toml
cargo_lock dev/java/native rata rata-dev-java
edit dev/java/README.md sed "s/<version>[0-9][^<]*<\/version>/<version>$v<\/version>/; s/rata-dev:[0-9][0-9.]*[0-9]\"/rata-dev:$v\"/"

# The book. A version number in it is always X.Y.Z, so these patterns match
# only versions.
n='[0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*'
# Rust: the dependency line, as major.minor.
for f in docs/develop/rust/*.md src/lib.rs; do
    edit "$f" sed "s/rata = { version = \"[0-9][0-9.]*\"/rata = { version = \"$major.$minor\"/g"
done
# rata's own output where it shows the current version (the version being
# replaced; examples from older versions keep theirs): `rata --version`, the
# `#@ generated ... by rata install X.Y.Z` line, the monitor's `info` name,
# and Windows' versioned runner copies.
o=$(printf '%s' "$old" | sed 's/\./\\./g')
for f in $(grep -rlE "^rata $o\$|\(\`rata $o\`\)|by rata install $o |rata-monitor $o\"|rata-cron-$o\.exe" docs --include='*.md' || true); do
    edit "$f" sed "s/^rata $o\$/rata $v/; s/(\`rata $o\`)/(\`rata $v\`)/g; s/by rata install $o /by rata install $v /g; s/rata-monitor $o\"/rata-monitor $v\"/g; s/rata-cron-$o\.exe/rata-cron-$v.exe/g"
done
# C and C++: `monitor_status --version`.
for f in docs/develop/c/getting-started.md docs/develop/cpp/getting-started.md; do
    edit "$f" sed "s/^built with $n, running $n\$/built with $v, running $v/"
done
# Python: the pins and the version check's output.
edit docs/develop/python/getting-started.md sed "s/rata-dev==$n/rata-dev==$v/g; s/^$n\$/$v/"
# JavaScript: the dependency and the version check's output.
edit docs/develop/js/getting-started.md sed "s/\"rata-dev\": \"\^$n\"/\"rata-dev\": \"^$v\"/; s/^$n\$/$v/"
# Java: Maven, Gradle, and the jar's file name.
for f in docs/develop/java/*.md; do
    edit "$f" sed "s/<version>$n<\/version>/<version>$v<\/version>/; s/rata-dev:$n\"/rata-dev:$v\"/g; s/rata-dev:$n'/rata-dev:$v'/g; s/rata-dev-$n\.jar/rata-dev-$v.jar/g"
done

echo "rata and rata-dev: $v"
grep -H '^version = ' Cargo.toml dev/c/Cargo.toml dev/python/pyproject.toml dev/python/Cargo.toml dev/js/Cargo.toml dev/java/native/Cargo.toml
grep -H '^  "version"' dev/js/package.json
grep -m1 -H '^  <version>' dev/java/pom.xml
grep -H 'VERSION_TEXT = ' dev/java/src/main/java/io/github/markuskimius/rata/Rata.java
grep -H '^#define RATA_VERSION_STRING' dev/c/include/rata.h
