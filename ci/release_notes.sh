#!/usr/bin/env bash
# Prints the changelog's section for the version in Cargo.toml: the text of its release. Links into
# the repo are pointed at the version's tag, because relative ones break on a release page.
set -euo pipefail
version=v$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
notes=$(awk -v v="## $version" '$0 == v {on = 1; next} /^## / {on = 0} on' CHANGELOG.md)
[ -n "$notes" ] || { echo "CHANGELOG.md has no section $version" >&2; exit 1; }
sed -E "s#\]\(([a-zA-Z][^):]*)\)#](https://github.com/kuma-djt/Roost/blob/$version/\1)#g" <<< "$notes"
