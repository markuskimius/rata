#!/bin/sh
# Build librata_rmp and lay it out as an install prefix: what each release
# archive holds, and what the tests check.
#
#   rmp/c/package.sh [--debug] [--target TRIPLE] PREFIX
#
# PREFIX (made if missing, and emptied first) gets:
#
#   include/rata_rmp.h, rata_rmp.hpp
#   lib/librata_rmp.a                    static (Windows: rata_rmp_static.lib)
#   lib/librata_rmp.so.N, librata_rmp.so -> librata_rmp.so.N        (Linux)
#   lib/librata_rmp.N.dylib, librata_rmp.dylib -> librata_rmp.N.dylib (macOS)
#   lib/rata_rmp.lib, bin/rata_rmp.dll   import library and DLL     (Windows)
#   lib/pkgconfig/rata_rmp.pc, rata_rmp_static.pc
#   lib/cmake/rata_rmp/rata_rmpConfig.cmake, rata_rmpConfigVersion.cmake
#   share/doc/rata_rmp/README.md, LICENSE-MIT, LICENSE-APACHE
#
# N is RMP_ABI_VERSION (src/abi.rs), which build.rs also puts in the
# library's SONAME or install name. The version is Cargo.toml's. Without
# --target, it builds for this machine; without --debug, a release build.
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
abi=$(sed -n 's/^pub const RMP_ABI_VERSION: u32 = \([0-9][0-9]*\);/\1/p' "$here/src/abi.rs")
if [ -z "$version" ] || [ -z "$abi" ]; then
    echo "package.sh: cannot read the version from Cargo.toml or src/abi.rs" >&2
    exit 1
fi
host=$("${RUSTC:-rustc}" -vV | sed -n 's/^host: //p')
triple=${target:-$host}
bits=$("${RUSTC:-rustc}" --print cfg --target "$triple" | sed -n 's/^target_pointer_width="\(.*\)"/\1/p')
pointer=$((bits / 8))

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
mkdir -p "$prefix/include" "$prefix/lib/pkgconfig" "$prefix/lib/cmake/rata_rmp" "$prefix/share/doc/rata_rmp"
prefix=$(cd "$prefix" && pwd)
cp "$here/include/rata_rmp.h" "$here/include/rata_rmp.hpp" "$prefix/include/"
cp "$here/README.md" "$here/../../LICENSE-MIT" "$here/../../LICENSE-APACHE" "$prefix/share/doc/rata_rmp/"

case "$triple" in
    *-windows-msvc)
        # cargo makes rata_rmp.lib (static) and rata_rmp.dll.lib (import);
        # the import library takes the plain name, as Windows libraries do.
        mkdir -p "$prefix/bin"
        cp "$out/rata_rmp.dll" "$prefix/bin/"
        cp "$out/rata_rmp.dll.lib" "$prefix/lib/rata_rmp.lib"
        cp "$out/rata_rmp.lib" "$prefix/lib/rata_rmp_static.lib"
        shared=bin/rata_rmp.dll soname= implib=lib/rata_rmp.lib static=rata_rmp_static.lib
        ;;
    *-apple-*)
        cp "$out/librata_rmp.dylib" "$prefix/lib/librata_rmp.$abi.dylib"
        ln -s "librata_rmp.$abi.dylib" "$prefix/lib/librata_rmp.dylib"
        cp "$out/librata_rmp.a" "$prefix/lib/"
        shared=lib/librata_rmp.$abi.dylib soname=@rpath/librata_rmp.$abi.dylib implib= static=librata_rmp.a
        ;;
    *-linux-* | *-freebsd* | *-netbsd* | *-openbsd* | *-dragonfly* | *-illumos* | *-solaris*)
        cp "$out/librata_rmp.so" "$prefix/lib/librata_rmp.so.$abi"
        ln -s "librata_rmp.so.$abi" "$prefix/lib/librata_rmp.so"
        cp "$out/librata_rmp.a" "$prefix/lib/"
        shared=lib/librata_rmp.so.$abi soname=librata_rmp.so.$abi implib= static=librata_rmp.a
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
fill "$here/rata_rmp.pc.in" "$native" > "$prefix/lib/pkgconfig/rata_rmp.pc"
fill "$here/rata_rmp_static.pc.in" "$native" > "$prefix/lib/pkgconfig/rata_rmp_static.pc"
sed -e "s|@STATIC@|lib/$static|g" "$here/cmake/rata_rmpConfig.cmake.in" > "$prefix/lib/cmake/rata_rmp/rata_rmpConfig.cmake.tmp"
fill "$prefix/lib/cmake/rata_rmp/rata_rmpConfig.cmake.tmp" "$cmake_native" > "$prefix/lib/cmake/rata_rmp/rata_rmpConfig.cmake"
rm "$prefix/lib/cmake/rata_rmp/rata_rmpConfig.cmake.tmp"
fill "$here/cmake/rata_rmpConfigVersion.cmake.in" "" > "$prefix/lib/cmake/rata_rmp/rata_rmpConfigVersion.cmake"

echo "librata_rmp $version ($triple, $profile) in $prefix"
