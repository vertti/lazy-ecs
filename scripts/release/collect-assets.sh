#!/usr/bin/env bash
# Usage: collect-assets.sh <dist-dir>
# Prints the release assets present in <dist-dir>, one path per line. Fails when a
# tier 1 archive or its checksum is missing; tier 2 assets are included only when built.
set -euo pipefail
shopt -s nullglob

dist="${1:?usage: collect-assets.sh <dist-dir>}"

missing=0
for target in aarch64-apple-darwin x86_64-unknown-linux-musl aarch64-unknown-linux-musl; do
  archive="$dist/lazy-ecs-$target.tar.gz"
  for file in "$archive" "$archive.sha256"; do
    if [ ! -f "$file" ]; then
      echo "missing tier 1 release asset: $file" >&2
      missing=1
    fi
  done
done
if [ "$missing" -ne 0 ]; then
  exit 1
fi

assets=("$dist"/*.tar.gz "$dist"/*.zip "$dist"/*.sha256)
printf '%s\n' "${assets[@]}"
