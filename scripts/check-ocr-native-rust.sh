#!/bin/sh
# Fails when the native OCR feature pulls in C or C++: a -sys crate, a crate that builds or generates foreign
# code, a package that links a native library, or a package that ships foreign source or a prebuilt library.
# Looks at normal and build dependencies on every platform. It covers exactly the command below, not docula-ocr
# with its default features and not the whole docula crate, see docs/05 section 2.
# In a package without a build script, the directories tests, examples and benches and packages nested outside src
# (a git checkout holds the whole repository) are left out: cargo compiles none of them for a dependency. A file there
# counts again when a source of the package names it, as include_str! does. A nested package that is a dependency is
# searched as a package of its own; what its build script takes from the directories of its parent is not seen.
# Usage: sh scripts/check-ocr-native-rust.sh [tree-file links-file dirs-file]
# (files replace cargo's output in tests; dirs-file has "name version build|plain directory" per line, where
# build stands for a package with a build script)
set -eu
package=docula-ocr
feature=native-ocr
banned='cc|cmake|bindgen|cxx|cxx-build|cpp|cpp_build|autotools|nasm-rs|pkg-config|vcpkg|system-deps|ort|onnxruntime|tesseract|leptess|opencv|tch'
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT

if [ $# -eq 3 ]; then
  cp "$1" "$tmp/tree"; cp "$2" "$tmp/links"; cp "$3" "$tmp/dirs"
else
  cargo tree --color never --locked -p "$package" --no-default-features --features "$feature" \
    --edges normal,build --target all --prefix none --format '{p}' > "$tmp/raw"
  sed 's/ (\*)$//' "$tmp/raw" | sort -u > "$tmp/tree"
  # Packages that declare `links`, i.e. a native library, and the directory of every package.
  cargo metadata --locked --format-version 1 > "$tmp/metadata"
  python3 -c '
import json, os, sys
with open(sys.argv[2], "w") as links, open(sys.argv[3], "w") as dirs:
    for package in json.load(open(sys.argv[1]))["packages"]:
        name = package["name"] + " v" + package["version"]
        kinds = [kind for target in package["targets"] for kind in target["kind"]]
        script = "build" if "custom-build" in kinds else "plain"
        print(name, script, os.path.dirname(package["manifest_path"]), file=dirs)
        if package["links"]:
            print(name, package["links"], file=links)
' "$tmp/metadata" "$tmp/links" "$tmp/dirs"
fi

# An empty or wrong tree must not pass.
grep -q '^rten v' "$tmp/tree" || { echo "error: no rten in the tree of $package/$feature; was the feature renamed?"; exit 2; }

awk '{print $1}' "$tmp/tree" | grep -E -- "(-sys|_sys)\$|-src\$|^($banned)\$" | sort -u > "$tmp/found" || true
while read -r name version library; do
  # These declare `links` only to keep a single copy of themselves; they have no native library.
  case $name in rayon-core | wasm-bindgen-shared) continue ;; esac
  if grep -q "^$name $version\( \|\$\)" "$tmp/tree"; then echo "$name (links $library)" >> "$tmp/found"; fi
done < "$tmp/links"

without_skipped() { # list file-for-the-rest: the paths of the list that are in none of the directories in $tmp/skip
  awk -v rest="$2" 'NR == FNR { skip[$0]; next }
    { for (s in skip) if (index($0, s "/") == 1) { print > rest; next } print }' "$tmp/skip" "$1"
}

# Foreign source and prebuilt libraries inside the packages themselves, whatever their name or manifest says.
searched=0
while read -r name version script dir; do
  grep -q "^$name $version\( \|\$\)" "$tmp/tree" || continue
  [ -d "$dir" ] || { echo "error: the source of $name $version is not at $dir"; exit 2; }
  searched=$((searched + 1))
  # What to skip; an empty list would skip nothing, so a build script gets one that matches no path.
  echo "$dir/." > "$tmp/skip"
  if [ "$script" = plain ]; then
    printf '%s\n' "$dir/tests" "$dir/examples" "$dir/benches" >> "$tmp/skip"
    find "$dir" -mindepth 2 -name Cargo.toml ! -path "$dir/src/*" -exec dirname {} \; >> "$tmp/skip"
  fi
  find "$dir" -type f \( \
    -iname '*.c' -o -iname '*.cc' -o -iname '*.cpp' -o -iname '*.cxx' -o -iname '*.h' -o -iname '*.hh' \
    -o -iname '*.hpp' -o -iname '*.hxx' -o -iname '*.m' -o -iname '*.mm' -o -iname '*.cu' -o -iname '*.s' \
    -o -iname '*.asm' -o -iname '*.a' -o -iname '*.lib' -o -iname '*.o' -o -iname '*.obj' -o -iname '*.so' \
    -o -iname '*.so.*' -o -iname '*.dylib' -o -iname '*.dll' -o -iname '*.wasm' \) -print > "$tmp/all"
  : > "$tmp/skipped"
  without_skipped "$tmp/all" "$tmp/skipped" > "$tmp/files"
  if [ -s "$tmp/skipped" ]; then
    find "$dir" -type f -name '*.rs' -print > "$tmp/rust"
    without_skipped "$tmp/rust" /dev/null | tr '\n' '\0' > "$tmp/sources"
    while read -r file; do
      if xargs -0 grep -lF -e "$(basename "$file")" /dev/null < "$tmp/sources" | grep -q .; then
        echo "$file" >> "$tmp/files"
      fi
    done < "$tmp/skipped"
  fi
  while read -r file; do echo "$name (contains ${file#"$dir"/})" >> "$tmp/found"; done < "$tmp/files"
done < "$tmp/dirs"
# Every package of the tree must have been searched.
[ "$searched" -eq "$(wc -l < "$tmp/tree")" ] || {
  echo "error: searched $searched packages, but the tree has $(wc -l < "$tmp/tree" | tr -d ' ')"; exit 2; }

if [ -s "$tmp/found" ]; then
  echo "error: $package with $feature must be native Rust, but depends on:"
  sed 's/^/  /' "$tmp/found"
  exit 1
fi
echo "ok: $(wc -l < "$tmp/tree" | tr -d ' ') packages in $package with $feature, none builds, links or contains C or C++"
