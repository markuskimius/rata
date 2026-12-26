#!/bin/sh
# Build librata (rata for C and C++, part of rata-dev) and lay it out as an
# install prefix: what each release archive holds, and what the tests
# check.
#
#   dev/c/package.sh [--debug] [--target TRIPLE] PREFIX
#
# PREFIX (made if missing, and emptied first) gets:
#
#   include/rata.h, rata.hpp
#   lib/librata.a                        static (Windows: rata_static.lib)
#   lib/librata.so.N, librata.so -> librata.so.N          (Linux)
#   lib/librata.N.dylib, librata.dylib -> librata.N.dylib (macOS)
#   lib/rata.lib, bin/rata.dll           import library and DLL (Windows)
#   lib/pkgconfig/rata.pc, rata_static.pc
#   lib/cmake/rata/rataConfig.cmake, rataConfigVersion.cmake
#   share/doc/rata-dev/README.md, LICENSE-MIT, LICENSE-APACHE
#
# N is RATA_ABI_VERSION (src/abi.rs), which build.rs also puts in the
# library's SONAME or install name. The version is Cargo.toml's. Without
# --target, it builds for this machine; without --debug, a release build.
#
# For Linux with musl (*-linux-musl), it builds with
# -C target-feature=-crt-static: Rust links musl targets statically by
# default, and then makes no shared library. Both libraries then use the
# system's musl, as programs on a musl system (such as Alpine) do. Build
# on such a system, or with a musl toolchain as CC and linker.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
profile=release
target=
while [ $# -gt 1 ]; do
    case "$1" in
        --debug) profile=debug ;;
        --target) target=$2; shift ;;
        *) break ;;
    esac
    shift
done
if [ $# -ne 1 ]; then
    echo "usage: $0 [--debug] [--target TRIPLE] PREFIX" >&2
    exit 2
fi
prefix=$1

version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$here/Cargo.toml" | head -1)
abi=$(sed -n 's/^pub const RATA_ABI_VERSION: u32 = \([0-9][0-9]*\);/\1/p' "$here/src/abi.rs")
if [ -z "$version" ] || [ -z "$abi" ]; then
    echo "package.sh: cannot read the version from Cargo.toml or src/abi.rs" >&2
    exit 1
fi
host=$("${RUSTC:-rustc}" -vV | sed -n 's/^host: //p')
triple=${target:-$host}
bits=$("${RUSTC:-rustc}" --print cfg --target "$triple" | sed -n 's/^target_pointer_width="\(.*\)"/\1/p')
pointer=$((bits / 8))

case "$triple" in
    *-linux-musl*)
        # A shared library needs a dynamically linked C library (see above).
        var=CARGO_TARGET_$(echo "$triple" | tr 'a-z.-' 'A-Z__')_RUSTFLAGS
        eval "flags=\${$var:-}"
        export "$var=${flags:+$flags }-C target-feature=-crt-static"
        ;;
esac

# One build, which also prints the system libraries the static library
# needs (cargo repeats the note when the build is already done). Without
# color, so the note can be matched.
set -- --color never --locked --manifest-path "$here/Cargo.toml" --lib
if [ "$profile" = release ]; then set -- "$@" --release; fi
if [ -n "$target" ]; then set -- "$@" --target "$target"; fi
log=$(mktemp)
if ! "${CARGO:-cargo}" rustc "$@" -- --print native-static-libs > "$log" 2>&1; then
    cat "$log" >&2
    rm -f "$log"
    exit 1
fi
esc=$(printf '\033')
native=$(sed -e "s/$esc\[[0-9;]*m//g" "$log" | sed -n 's/^note: native-static-libs: //p' | tail -1 | tr -d '\r')
rm -f "$log"
if [ -z "$native" ]; then
    echo "package.sh: cargo printed no native-static-libs" >&2
    exit 1
fi

out=${CARGO_TARGET_DIR:-$here/target}
if [ -n "$target" ]; then out=$out/$target; fi
out=$out/$profile

rm -rf "$prefix"
mkdir -p "$prefix/include" "$prefix/lib/pkgconfig" "$prefix/lib/cmake/rata" "$prefix/share/doc/rata-dev"
prefix=$(cd "$prefix" && pwd)
cp "$here/include/rata.h" "$here/include/rata.hpp" "$prefix/include/"
cp "$here/README.md" "$here/../../LICENSE-MIT" "$here/../../LICENSE-APACHE" "$prefix/share/doc/rata-dev/"

case "$triple" in
    *-windows-msvc)
        # cargo makes rata.lib (static) and rata.dll.lib (import); the
        # import library takes the plain name, as Windows libraries do.
        mkdir -p "$prefix/bin"
        cp "$out/rata.dll" "$prefix/bin/"
        cp "$out/rata.dll.lib" "$prefix/lib/rata.lib"
        cp "$out/rata.lib" "$prefix/lib/rata_static.lib"
        shared=bin/rata.dll soname= implib=lib/rata.lib static=rata_static.lib
        ;;
    *-apple-*)
        cp "$out/librata.dylib" "$prefix/lib/librata.$abi.dylib"
        ln -s "librata.$abi.dylib" "$prefix/lib/librata.dylib"
        cp "$out/librata.a" "$prefix/lib/"
        shared=lib/librata.$abi.dylib soname=@rpath/librata.$abi.dylib implib= static=librata.a
        ;;
    *-linux-* | *-freebsd* | *-netbsd* | *-openbsd* | *-dragonfly* | *-illumos* | *-solaris*)
        if [ ! -f "$out/librata.so" ]; then
            echo "package.sh: cargo made no shared library for $triple" >&2
            exit 1
        fi
        cp "$out/librata.so" "$prefix/lib/librata.so.$abi"
        ln -s "librata.so.$abi" "$prefix/lib/librata.so"
        cp "$out/librata.a" "$prefix/lib/"
        shared=lib/librata.so.$abi soname=librata.so.$abi implib= static=librata.a
        ;;
    *)
        echo "package.sh: no layout for $triple" >&2
        exit 1
        ;;
esac

# The system libraries as CMake link items: "-framework X" is two words,
# so it becomes -Wl,-framework,X; MSVC's /defaultlib:X becomes
# -defaultlib:X, since CMake reads an item starting with / as a path.
cmake_native=
skip=
for w in $native; do
    if [ -n "$skip" ]; then
        item="-Wl,-framework,$w"
        skip=
    elif [ "$w" = -framework ]; then
        skip=1
        continue
    else
        case "$w" in
            /*) item="-${w#/}" ;;
            *) item=$w ;;
        esac
    fi
    cmake_native="${cmake_native:+$cmake_native;}$item"
done

fill() {
    sed -e "s|@VERSION@|$version|g" \
        -e "s|@TARGET@|$triple|g" \
        -e "s|@SHARED@|$shared|g" \
        -e "s|@SONAME@|$soname|g" \
        -e "s|@IMPLIB@|$implib|g" \
        -e "s|@STATIC@|$static|g" \
        -e "s|@SIZEOF_VOID_P@|$pointer|g" \
        -e "s|@NATIVE_LIBS@|$2|g" \
        "$1"
}
fill "$here/rata.pc.in" "$native" > "$prefix/lib/pkgconfig/rata.pc"
fill "$here/rata_static.pc.in" "$native" > "$prefix/lib/pkgconfig/rata_static.pc"
sed -e "s|@STATIC@|lib/$static|g" "$here/cmake/rataConfig.cmake.in" > "$prefix/lib/cmake/rata/rataConfig.cmake.tmp"
fill "$prefix/lib/cmake/rata/rataConfig.cmake.tmp" "$cmake_native" > "$prefix/lib/cmake/rata/rataConfig.cmake"
rm "$prefix/lib/cmake/rata/rataConfig.cmake.tmp"
fill "$here/cmake/rataConfigVersion.cmake.in" "" > "$prefix/lib/cmake/rata/rataConfigVersion.cmake"

echo "librata $version ($triple, $profile) in $prefix"
