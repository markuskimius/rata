#!/bin/sh
# Compile and run the tests with plain javac and java (no Maven needed).
# Some tests use the rata and rmp binaries: cargo build first.
#
# build/test-classes: the library and its tests. build/examples: the library
# and the examples in rmp/examples/java (one folder each, so no class path
# needs a separator, which differs on Windows). Both are used on the class
# path, so they leave out module-info.java. build/modules: the library as a
# module, in a jar, and src/test/module's program that requires it, run on
# the module path.
set -e
cd "$(dirname "$0")"
rm -rf build/test-classes build/examples build/module build/modules build/module-example
lib=$(find src/main/java -name '*.java' ! -name module-info.java)
javac -Xlint:all,-try -Werror --release 17 -d build/test-classes $lib $(find src/test/java -name '*.java')
javac -Xlint:all,-try -Werror --release 17 -d build/examples $lib ../examples/java/*.java
javac -Xlint:all,-try -Werror --release 17 -d build/module $(find src/main/java -name '*.java')
mkdir -p build/modules
jar --create --file build/modules/rata-rmp.jar -C build/module .
javac -Xlint:all,-try -Werror --release 17 --module-path build/modules -d build/modules/rmp.consumer $(find src/test/module/rmp.consumer -name '*.java')
# The guide's module-info.java (rmp/examples/java/module).
javac -Xlint:all,-try -Werror --release 17 --module-path build/modules -d build/module-example ../examples/java/module/module-info.java

status=0
java -cp build/test-classes -Drmp.repo=../.. io.github.markuskimius.rata.rmp.RmpTest || status=1
echo "== the library as a module (src/test/module)"
java --module-path build/modules -m rmp.consumer/rmp.consumer.Main || status=1
echo "== the examples' own tests (rmp/examples/java/PricesTest.java)"
java -cp build/examples PricesTest || status=1
echo "== the examples: quick starts, and PRICES under rata (with MonitorStatus)"
java -cp build/test-classes -Drmp.repo=../.. -Drmp.examples=build/examples io.github.markuskimius.rata.rmp.ExamplesTest || status=1
exit $status
