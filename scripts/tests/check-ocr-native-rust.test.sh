#!/bin/sh
# Self-test of scripts/check-ocr-native-rust.sh. Usage: sh scripts/tests/check-ocr-native-rust.test.sh
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
fails=0

run_case() { # name expected-exit tree links
  printf '%b' "$3" > "$tmp/tree"; printf '%b' "$4" > "$tmp/links"
  got=0; sh "$here/check-ocr-native-rust.sh" "$tmp/tree" "$tmp/links" > "$tmp/out" || got=$?
  if [ "$got" = "$2" ]; then echo "ok   $1"; else echo "FAIL $1: wanted exit $2, got $got"; cat "$tmp/out"; fails=1; fi
}

run_case "pure Rust"                    0 'rten v0.28.0\nsha2 v0.10.9\n' ''
run_case "a -sys crate"                 1 'rten v0.28.0\nopenssl-sys v0.9.1\n' ''
run_case "a C compiler driver"          1 'rten v0.28.0\ncc v1.2.0\n' ''
run_case "a name that only contains cc" 0 'rten v0.28.0\naccess v1.0.0\n' ''
run_case "a linked library"             1 'rten v0.28.0\nring v0.17.0\n' 'ring v0.17.0 ring_core\n'
run_case "a link outside the tree"      0 'rten v0.28.0\n' 'ring v0.17.0 ring_core\n'
run_case "rayon-core's marker"          0 'rten v0.28.0\nrayon-core v1.13.0\n' 'rayon-core v1.13.0 rayon-core\n'
run_case "a tree without the engine"    2 'image v0.25.0\n' ''
[ "$fails" -eq 0 ] && echo "check-ocr-native-rust: all cases pass"
exit "$fails"
