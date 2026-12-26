#!/bin/sh
# Compile and run the tests with plain javac and java (no Maven needed).
# Some tests use the rata and rmp binaries: cargo build first.
#
# build/test-classes: the library and its tests. build/examples: the library
# and the examples in rmp/examples/java (one folder each, so no class path
# needs a separator, which differs on Windows).
set -e
cd "$(dirname "$0")"
rm -rf build/test-classes build/examples
javac -Xlint:all,-try -Werror --release 17 -d build/test-classes $(find src/main/java src/test/java -name '*.java')
javac -Xlint:all,-try -Werror --release 17 -d build/examples $(find src/main/java -name '*.java') ../examples/java/*.java

status=0
java -cp build/test-classes -Drmp.repo=../.. io.github.markuskimius.rata.rmp.RmpTest || status=1
echo "== the examples' own tests (rmp/examples/java/PricesTest.java)"
java -cp build/examples PricesTest || status=1
echo "== the examples: quick starts, and PRICES under rata"
java -cp build/test-classes -Drmp.repo=../.. -Drmp.examples=build/examples io.github.markuskimius.rata.rmp.ExamplesTest || status=1
exit $status
