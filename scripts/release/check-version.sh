#!/usr/bin/env bash
# Usage: check-version.sh <tag>
# Fails unless the tag is "v" + the workspace version and both internal path dependencies carry that version.
set -euo pipefail

tag="${1:?usage: check-version.sh <tag>}"
version=$(grep -m1 '^version = ' Cargo.toml | cut -d'"' -f2)

if [ "$tag" != "v$version" ]; then
  echo "tag $tag does not match workspace version $version (expected v$version)" >&2
  exit 1
fi

for dep in lazy-ecs-core lazy-ecs-aws; do
  if ! grep -q "^$dep = { path = \"crates/$dep\", version = \"$version\" }" Cargo.toml; then
    echo "$dep in [workspace.dependencies] is not at version $version" >&2
    exit 1
  fi
done
echo "release version $version"
