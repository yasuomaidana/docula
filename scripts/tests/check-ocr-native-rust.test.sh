#!/bin/sh
# Self-test of scripts/check-ocr-native-rust.sh. Usage: sh scripts/tests/check-ocr-native-rust.test.sh
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
fails=0

check() { # name expected-exit, with the tree, links and dirs files in place
  got=0; sh "$here/check-ocr-native-rust.sh" "$tmp/tree" "$tmp/links" "$tmp/dirs" > "$tmp/out" || got=$?
  if [ "$got" = "$2" ]; then echo "ok   $1"; else echo "FAIL $1: wanted exit $2, got $got"; cat "$tmp/out"; fails=1; fi
}

run_case() { # name expected-exit tree links
  printf '%b' "$3" > "$tmp/tree"; printf '%b' "$4" > "$tmp/links"
  mkdir -p "$tmp/clean"
  while read -r package; do echo "$package plain $tmp/clean"; done < "$tmp/tree" > "$tmp/dirs"
  check "$1" "$2"
}

file_case() { # name expected-exit file-in-the-package [build] [directory of a nested package]
  rm -rf "$tmp/package"; mkdir -p "$(dirname "$tmp/package/$3")"; : > "$tmp/package/$3"
  : > "$tmp/package/Cargo.toml"
  if [ -n "${5:-}" ]; then mkdir -p "$tmp/package/$5"; : > "$tmp/package/$5/Cargo.toml"; fi
  echo 'rten v0.28.0' > "$tmp/tree"; : > "$tmp/links"
  echo "rten v0.28.0 ${4:-plain} $tmp/package" > "$tmp/dirs"
  check "$1" "$2"
}

run_case "pure Rust"                    0 'rten v0.28.0\nsha2 v0.10.9\n' ''
run_case "a -sys crate"                 1 'rten v0.28.0\nopenssl-sys v0.9.1\n' ''
run_case "a C compiler driver"          1 'rten v0.28.0\ncc v1.2.0\n' ''
run_case "a name that only contains cc" 0 'rten v0.28.0\naccess v1.0.0\n' ''
run_case "a linked library"             1 'rten v0.28.0\nring v0.17.0\n' 'ring v0.17.0 ring_core\n'
run_case "a link outside the tree"      0 'rten v0.28.0\n' 'ring v0.17.0 ring_core\n'
run_case "rayon-core's marker"          0 'rten v0.28.0\nrayon-core v1.13.0\n' 'rayon-core v1.13.0 rayon-core\n'
run_case "a tree without the engine"    2 'image v0.25.0\n' ''
file_case "Rust source"                 0 src/kernels.rs
file_case "C source"                    1 src/kernels/dot.c
file_case "a C++ header, upper case"    1 include/KERNEL.HPP
file_case "assembly"                    1 asm/x86_64.S
file_case "a prebuilt library"          1 lib/libdot.a
file_case "a versioned shared library"  1 lib/libdot.so.1
file_case "a name with a space"         1 'src/old kernels.cc'
file_case "a letter that is not C"      0 docs/notes.css
file_case "C++ that makes test data"    0 tests/data/golden.cpp
file_case "C++ in an example"           0 examples/dump.cpp
file_case "tests with a build script"   1 tests/data/golden.cpp build
file_case "a name that begins with tests" 1 tests-support/dot.c
file_case "tests deeper in the source"  1 src/tests/dot.c
file_case "C in a nested package"       0 tools/gate/main.cpp plain tools/gate
file_case "nested, with a build script" 1 tools/gate/main.cpp build tools/gate
file_case "C beside a nested package"   1 tools/dot.c plain tools/gate
file_case "C beside a package under src"  1 src/kernels/dot.c plain src/kernels

include_case() { # name expected-exit directory-of-the-assembly source-that-names-it
  rm -rf "$tmp/package"; mkdir -p "$tmp/package/$3" "$tmp/package/src" "$tmp/package/tools"
  : > "$tmp/package/Cargo.toml"; : > "$tmp/package/tools/Cargo.toml"; : > "$tmp/package/$3/k.s"
  mkdir -p "$(dirname "$tmp/package/$4")"
  printf 'global_asm!(include_str!(\n    "../%s/k.s"\n));\n' "$3" > "$tmp/package/$4"
  check "$1" "$2"
}
include_case "assembly included from tests"            1 tests src/lib.rs
include_case "assembly included from a nested package" 1 tools src/lib.rs
include_case "assembly that only a test includes"      0 tests/data tests/a.rs

# The nested package is a dependency as well: it is searched by itself although its parent leaves it out.
rm -rf "$tmp/package"; mkdir -p "$tmp/package/tools/gate/src"
: > "$tmp/package/Cargo.toml"; : > "$tmp/package/tools/gate/Cargo.toml"; : > "$tmp/package/tools/gate/src/dot.c"
printf 'rten v0.28.0\ngate v0.1.0\n' > "$tmp/tree"
printf 'rten v0.28.0 plain %s\ngate v0.1.0 plain %s\n' "$tmp/package" "$tmp/package/tools/gate" > "$tmp/dirs"
check "a nested package that is itself a dependency" 1

echo 'rten v0.28.0' > "$tmp/tree"; : > "$tmp/links"; : > "$tmp/dirs"
check "a package that was not searched" 2
echo "rten v0.28.0 plain $tmp/nowhere" > "$tmp/dirs"
check "a package without its source" 2

[ "$fails" -eq 0 ] && echo "check-ocr-native-rust: all cases pass"
exit "$fails"
