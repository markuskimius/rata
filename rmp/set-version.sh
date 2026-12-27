#!/bin/sh
# Set the version of every library package (rata-dev for C and C++ in
# dev/c, for Python in dev/python, for Node in dev/js, and for Java in
# dev/java), which the publish workflow requires to match: rmp/set-version.sh 0.1.0
set -e
v=$1
case "$v" in
  [0-9]*.[0-9]*.[0-9]*) ;;
  *) echo "usage: $0 X.Y.Z" >&2; exit 2 ;;
esac
cd "$(dirname "$0")"
sed_i() { sed "$1" "$2" > "$2.tmp" && mv "$2.tmp" "$2"; }
# Python: the package (pyproject.toml) and its native module (Cargo.toml),
# whose version rata.version() reports.
sed_i "s/^version = \".*\"/version = \"$v\"/" ../dev/python/pyproject.toml
sed_i "s/^version = \".*\"/version = \"$v\"/" ../dev/python/Cargo.toml
# Node: the package (package.json) and its native addon (Cargo.toml), whose
# version the package's `version` reports.
sed_i "s/^  \"version\": \".*\",/  \"version\": \"$v\",/" ../dev/js/package.json
sed_i "s/^version = \".*\"/version = \"$v\"/" ../dev/js/Cargo.toml
# Java: the package (pom.xml: only the project's own <version>, the first
# one indented by two spaces), Rata.VERSION, and the JNI library
# (native/Cargo.toml), which must match it.
awk -v v="$v" '!done && /^  <version>.*<\/version>/ { print "  <version>" v "</version>"; done = 1; next } { print }' \
  ../dev/java/pom.xml > ../dev/java/pom.xml.tmp && mv ../dev/java/pom.xml.tmp ../dev/java/pom.xml
sed_i "s/^    private static final String VERSION_TEXT = \".*\";/    private static final String VERSION_TEXT = \"$v\";/" ../dev/java/src/main/java/io/github/markuskimius/rata/Rata.java
sed_i "s/^version = \".*\"/version = \"$v\"/" ../dev/java/native/Cargo.toml
sed_i "s/^version = \".*\"/version = \"$v\"/" ../dev/c/Cargo.toml
# rata.h's version macros (dev/c/tests/header.rs checks them against Cargo.toml).
IFS=. read -r major minor patch <<EOF
$v
EOF
sed_i "s/^#define RATA_VERSION_MAJOR .*/#define RATA_VERSION_MAJOR $major/; s/^#define RATA_VERSION_MINOR .*/#define RATA_VERSION_MINOR $minor/; s/^#define RATA_VERSION_PATCH .*/#define RATA_VERSION_PATCH $patch/; s/^#define RATA_VERSION_STRING .*/#define RATA_VERSION_STRING \"$v\"/" ../dev/c/include/rata.h
sed_i "s/<version>[0-9][^<]*<\/version>/<version>$v<\/version>/; s/rata-dev:[0-9][0-9.]*[0-9]\"/rata-dev:$v\"/" ../dev/java/README.md
# The Python chapter's pins and version check.
sed_i "s/rata-dev==[0-9][0-9.]*[0-9]/rata-dev==$v/g; s/^[0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*\$/$v/" ../docs/develop/python/getting-started.md
# The JavaScript chapter's dependency and version check.
sed_i "s/\"rata-dev\": \"\^[0-9][0-9.]*[0-9]\"/\"rata-dev\": \"^$v\"/; s/^[0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*\$/$v/" ../docs/develop/js/getting-started.md
# The Java chapters' Maven, Gradle, and jar commands.
for f in ../docs/develop/java/*.md; do
  sed_i "s/<version>[0-9][^<]*<\/version>/<version>$v<\/version>/; s/rata-dev:[0-9][0-9.]*[0-9]\"/rata-dev:$v\"/g; s/rata-dev:[0-9][0-9.]*[0-9]'/rata-dev:$v'/g; s/rata-dev-[0-9][0-9.]*[0-9]\.jar/rata-dev-$v.jar/g" "$f"
done
(cd ../dev/c && cargo update -p rata-dev-c --offline >/dev/null 2>&1 || cargo update -p rata-dev-c)
(cd ../dev/python && cargo update -p rata-dev-python --offline >/dev/null 2>&1 || cargo update -p rata-dev-python)
(cd ../dev/js && cargo update -p rata-dev-js --offline >/dev/null 2>&1 || cargo update -p rata-dev-js)
(cd ../dev/java/native && cargo update -p rata-dev-java --offline >/dev/null 2>&1 || cargo update -p rata-dev-java)
grep -H '^version = \|"version"' ../dev/python/pyproject.toml ../dev/python/Cargo.toml ../dev/js/package.json ../dev/js/Cargo.toml ../dev/java/native/Cargo.toml ../dev/c/Cargo.toml
grep -m1 -H '^  <version>' ../dev/java/pom.xml
