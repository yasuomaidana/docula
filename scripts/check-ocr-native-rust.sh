#!/bin/sh
# Fails when the native OCR feature pulls in C or C++: a -sys crate, a crate that builds or generates foreign
# code, or a package that links a native library. Looks at normal and build dependencies on every platform.
# Usage: sh scripts/check-ocr-native-rust.sh [tree-file links-file]   (files replace cargo's output in tests)
set -eu
package=docula-ocr
feature=native-ocr
banned='cc|cmake|bindgen|cxx|cxx-build|cpp|cpp_build|autotools|nasm-rs|pkg-config|vcpkg|system-deps|ort|onnxruntime|tesseract|leptess|opencv|tch'
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT

if [ $# -eq 2 ]; then
  cp "$1" "$tmp/tree"; cp "$2" "$tmp/links"
else
  cargo tree --locked -p "$package" --no-default-features --features "$feature" \
    --edges normal,build --target all --prefix none --format '{p}' > "$tmp/raw"
  sed 's/ (\*)$//' "$tmp/raw" | sort -u > "$tmp/tree"
  # Packages that declare `links`, i.e. a native library.
  cargo metadata --locked --format-version 1 > "$tmp/metadata"
  python3 -c '
import json, sys
for package in json.load(open(sys.argv[1]))["packages"]:
    if package["links"]:
        print(package["name"], "v" + package["version"], package["links"])
' "$tmp/metadata" > "$tmp/links"
fi

# An empty or wrong tree must not pass.
grep -q '^rten v' "$tmp/tree" || { echo "error: no rten in the tree of $package/$feature; was the feature renamed?"; exit 2; }

awk '{print $1}' "$tmp/tree" | grep -E -- "(-sys|_sys)\$|-src\$|^($banned)\$" | sort -u > "$tmp/found" || true
while read -r name version library; do
  # These declare `links` only to keep a single copy of themselves; they have no native library.
  case $name in rayon-core | wasm-bindgen-shared) continue ;; esac
  if grep -q "^$name $version\( \|\$\)" "$tmp/tree"; then echo "$name (links $library)" >> "$tmp/found"; fi
done < "$tmp/links"

if [ -s "$tmp/found" ]; then
  echo "error: $package with $feature must be native Rust, but depends on:"
  sed 's/^/  /' "$tmp/found"
  exit 1
fi
echo "ok: $(wc -l < "$tmp/tree" | tr -d ' ') packages in $package with $feature, none builds or links C or C++"
