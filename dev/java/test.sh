#!/bin/sh
# Build the native library (cargo, in native/), then compile and run the
# tests with plain javac and java (no Maven needed). Some tests use rata's
# binaries: from the repository root, first
#
#     cargo build --bin rata --bin rmp --bin rata-cron --bin rata-monitor --example testsvc
#
# build/test-classes: the library and its tests. build/examples: the library
# and the examples in rmp/examples/java (one folder each, so no class path
# needs a separator, which differs on Windows). Both are used on the class
# path, so they leave out module-info.java, and load the native library from
# native/target/debug (-Drata.dev.native). build/natives: that library as
# the jar carries it (io/github/markuskimius/rata/native/<target>/), which
# the module test's jar and the examples' prices.jar include, so they load it
# as a published jar does. build/modules: the library as a module, in a jar,
# and src/test/module's program that requires it, run on the module path.
#
# CARGO_FLAGS adds options to cargo (CI: --locked); JAVA_TEST_OPTS adds
# options to every test JVM (such as -Djava.io.tmpdir=...).
set -e
cd "$(dirname "$0")"
(cd native && cargo build $CARGO_FLAGS)
case "$(uname -s)" in
  Darwin) lib=librata_dev_java.dylib ;;
  MINGW* | MSYS* | CYGWIN* | Windows_NT) lib=rata_dev_java.dll ;;
  *) lib=librata_dev_java.so ;;
esac
native=native/target/debug/$lib
test -f "$native" || { echo "test.sh: no $native" >&2; exit 1; }
# The repository's binaries on PATH: the library finds rata-cron there, to run jobs.
PATH="$(cd ../.. && pwd)/target/debug:$PATH"
export PATH

rm -rf build/test-classes build/examples build/module build/modules build/module-example build/natives
lib_src=$(find src/main/java -name '*.java' ! -name module-info.java)
javac -Xlint:all,-try -Werror --release 17 -d build/test-classes $lib_src $(find src/test/java -name '*.java')
javac -Xlint:all,-try -Werror --release 17 -d build/examples $lib_src ../../rmp/examples/java/*.java
javac -Xlint:all,-try -Werror --release 17 -d build/module $(find src/main/java -name '*.java')

# The native library where the jar has it, for this platform's target.
target=$(java $JAVA_TEST_OPTS --enable-native-access=ALL-UNNAMED -cp build/test-classes io.github.markuskimius.rata.Target | tr -d '\r')
mkdir -p "build/natives/io/github/markuskimius/rata/native/$target"
cp "$native" "build/natives/io/github/markuskimius/rata/native/$target/"

mkdir -p build/modules
jar --create --file build/modules/rata-dev.jar -C build/module . -C build/natives .
javac -Xlint:all,-try -Werror --release 17 --module-path build/modules -d build/modules/rata.consumer $(find src/test/module/rata.consumer -name '*.java')
# The guide's module-info.java (rmp/examples/java/module).
javac -Xlint:all,-try -Werror --release 17 --module-path build/modules -d build/module-example ../../rmp/examples/java/module/module-info.java

opts="$JAVA_TEST_OPTS -Drata.dev.native=$native -Drata.repo=../.."
status=0
echo "== RMP (RmpTest)"
java $opts --enable-native-access=ALL-UNNAMED -cp build/test-classes io.github.markuskimius.rata.rmp.RmpTest || status=1
echo "== the install, services, monitor, jobs, REX, and datetime (InstallTest)"
java $opts --enable-native-access=ALL-UNNAMED -cp build/test-classes io.github.markuskimius.rata.InstallTest || status=1
echo "== the library as a module, from its jar (src/test/module)"
(unset RATA_DEV_NATIVE; java $JAVA_TEST_OPTS --enable-native-access=io.github.markuskimius.rata --module-path build/modules -m rata.consumer/rata.consumer.Main) || status=1
echo "== the examples' own tests (rmp/examples/java/PricesTest.java)"
java $opts --enable-native-access=ALL-UNNAMED -cp build/examples PricesTest || status=1
echo "== the examples: quick starts, PRICES under rata (with MonitorStatus), and the library chapters'"
java $opts --enable-native-access=ALL-UNNAMED -Drata.examples=build/examples -Drata.natives=build/natives -cp build/test-classes io.github.markuskimius.rata.rmp.ExamplesTest || status=1
exit $status
