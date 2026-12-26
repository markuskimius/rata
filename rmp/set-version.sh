#!/bin/sh
# Set the version of every RMP library package (C, Python, JavaScript,
# Java), which the publish workflow requires to match: rmp/set-version.sh 0.1.0
set -e
v=$1
case "$v" in
  [0-9]*.[0-9]*.[0-9]*) ;;
  *) echo "usage: $0 X.Y.Z" >&2; exit 2 ;;
esac
cd "$(dirname "$0")"
sed_i() { sed "$1" "$2" > "$2.tmp" && mv "$2.tmp" "$2"; }
sed_i "s/^version = \".*\"/version = \"$v\"/" python/pyproject.toml
sed_i "s/^__version__ = \".*\"/__version__ = \"$v\"/" python/src/rata_rmp/__init__.py
sed_i "s/^  \"version\": \".*\",/  \"version\": \"$v\",/" js/package.json
# Only the project's own <version> (the first one indented by two spaces).
awk -v v="$v" '!done && /^  <version>.*<\/version>/ { print "  <version>" v "</version>"; done = 1; next } { print }' \
  java/pom.xml > java/pom.xml.tmp && mv java/pom.xml.tmp java/pom.xml
sed_i "s/^    private static final String VERSION_TEXT = \".*\";/    private static final String VERSION_TEXT = \"$v\";/" java/src/main/java/io/github/markuskimius/rata/rmp/Rmp.java
sed_i "s/^version = \".*\"/version = \"$v\"/" c/Cargo.toml
# rata_rmp.h's version macros (tests/header.rs checks them against Cargo.toml).
IFS=. read -r major minor patch <<EOF
$v
EOF
sed_i "s/^#define RATA_RMP_VERSION_MAJOR .*/#define RATA_RMP_VERSION_MAJOR $major/; s/^#define RATA_RMP_VERSION_MINOR .*/#define RATA_RMP_VERSION_MINOR $minor/; s/^#define RATA_RMP_VERSION_PATCH .*/#define RATA_RMP_VERSION_PATCH $patch/; s/^#define RATA_RMP_VERSION_STRING .*/#define RATA_RMP_VERSION_STRING \"$v\"/" c/include/rata_rmp.h
sed_i "s/<version>[0-9][^<]*<\/version>/<version>$v<\/version>/" java/README.md
# The Java chapter's Maven, Gradle, and jar commands.
sed_i "s/<version>[0-9][^<]*<\/version>/<version>$v<\/version>/; s/rata-rmp:[0-9][0-9.]*\"/rata-rmp:$v\"/; s/rata-rmp-[0-9][0-9.]*[0-9]\.jar/rata-rmp-$v.jar/g" ../docs/develop/languages/java.md
(cd c && cargo update -p rata-rmp-c --offline >/dev/null 2>&1 || cargo update -p rata-rmp-c)
grep -H '^version = \|^__version__\|"version"' python/pyproject.toml python/src/rata_rmp/__init__.py js/package.json c/Cargo.toml
grep -m1 -H '^  <version>' java/pom.xml
