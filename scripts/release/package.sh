#!/usr/bin/env bash
# Usage: package.sh <target> <out-dir>
# Archives target/<target>/release/lazy-ecs[.exe] with LICENSE and README.md as
# lazy-ecs-<target>.tar.gz (.zip on Windows) and writes lazy-ecs-<target>.<ext>.sha256 next to it.
set -euo pipefail

target="${1:?usage: package.sh <target> <out-dir>}"
out="${2:?usage: package.sh <target> <out-dir>}"
release_dir="target/$target/release"
name="lazy-ecs-$target"

mkdir -p "$out"
out=$(cd "$out" && pwd)
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
cp LICENSE README.md "$stage/"

case "$target" in
  *-windows-*)
    cp "$release_dir/lazy-ecs.exe" "$stage/"
    archive="$name.zip"
    (cd "$stage" && 7z a -tzip "$out/$archive" lazy-ecs.exe LICENSE README.md >/dev/null)
    ;;
  *)
    cp "$release_dir/lazy-ecs" "$stage/"
    archive="$name.tar.gz"
    tar -czf "$out/$archive" -C "$stage" lazy-ecs LICENSE README.md
    ;;
esac

cd "$out"
if command -v sha256sum >/dev/null; then
  sha256sum "$archive" >"$archive.sha256"
else
  shasum -a 256 "$archive" >"$archive.sha256"
fi
cat "$archive.sha256"
