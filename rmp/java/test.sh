#!/bin/sh
# Compile and run the tests with plain javac and java (no Maven needed).
# Some tests use the rata and rmp binaries: cargo build first.
set -e
cd "$(dirname "$0")"
rm -rf build/test-classes
javac -Xlint:all,-try -Werror --release 17 -d build/test-classes $(find src/main/java src/test/java -name '*.java')
exec java -cp build/test-classes -Drmp.repo=../.. io.github.markuskimius.rata.rmp.RmpTest
