#!/usr/bin/env bash
# Usage: check-static.sh <elf-binary>
# Fails when the binary names a program interpreter or needs a shared library.
set -euo pipefail

bin="${1:?usage: check-static.sh <elf-binary>}"

headers=$(readelf -lW "$bin")
dynamic=$(readelf -dW "$bin")

if grep -q INTERP <<<"$headers"; then
  echo "$bin has a program interpreter" >&2
  exit 1
fi
if grep NEEDED <<<"$dynamic" >&2; then
  echo "$bin has NEEDED entries" >&2
  exit 1
fi
echo "$bin is static"
