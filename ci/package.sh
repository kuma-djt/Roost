#!/usr/bin/env bash
# Put one target's release build of Roost, the demo and the docs in one folder, and archive it.
# Runs from the repo root after `cargo build --release --target <target>`. Prints the folder.
#
#   ci/package.sh <target> <name> <out dir>
set -euo pipefail
target=$1 name=$2 out=$3
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
folder=roost-$version-$name
for doc in README.md docs/start.md; do
  grep -q "/v$version/roost-$version-linux-arm64.tar.gz" "$doc" || { echo "$doc does not name v$version's download" >&2; exit 1; }
done
dir=$out/$folder
rm -rf "$dir"
mkdir -p "$dir/docs/look" "$dir/examples" "$dir/maps" "$dir/ui" "$dir/licenses"
cp "target/$target/release/roost" README.md CHANGELOG.md LICENSE "$dir/"
cp docs/maps.md docs/settings.md "$dir/docs/"
cp docs/look/view.png docs/look/get-a-map.png "$dir/docs/look/"
cp examples/demo.jsonl examples/registry.fictional.json examples/context.fictional.json "$dir/examples/"
# The startup guide and its pictures.
cp docs/start.md "$dir/docs/"
cp docs/look/start-*.png "$dir/docs/look/"
# The page that makes street map files, and the parts of Roost's own page it is built from.
cp -r get-map "$dir/"
cp ui/map.js ui/pmtiles.js ui/style.css ui/atkinson-*.woff2 "$dir/ui/"
# What is compiled into the program, and its terms: the typeface, the crates, Rust's own library.
cp ui/atkinson-LICENSE.txt "$dir/licenses/"
cp "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" "$dir/licenses/rust-library.html"
python3 ci/third_party.py "$target" > "$dir/licenses/crates.txt"
tar -czf "$out/$folder.tar.gz" -C "$out" "$folder"
echo "$dir"
