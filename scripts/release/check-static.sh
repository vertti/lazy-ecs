#!/usr/bin/env bash
# Usage: check-static.sh <elf-binary>
# Fails when the binary names a program interpreter or needs a shared library.
set -euo pipefail

bin="${1:?usage: check-static.sh <elf-binary>}"

if readelf -lW "$bin" | grep -q INTERP; then
  echo "$bin has a program interpreter" >&2
  exit 1
fi
if readelf -dW "$bin" | grep -q NEEDED; then
  echo "$bin has NEEDED entries" >&2
  readelf -dW "$bin" | grep NEEDED >&2
  exit 1
fi
echo "$bin is static"
