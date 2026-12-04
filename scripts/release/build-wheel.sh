#!/usr/bin/env bash
# Usage: build-wheel.sh <target> <out-dir> [maturin --compatibility values...]
# Builds the wheel from packaging/pypi, then fails unless it contains LICENSE and its
# binary runs --version.
set -euo pipefail

target="${1:?usage: build-wheel.sh <target> <out-dir> [compat...]}"
out="${2:?usage: build-wheel.sh <target> <out-dir> [compat...]}"
shift 2
root="$(cd "$(dirname "$0")/../.." && pwd)"

mkdir -p "$out"
out="$(cd "$out" && pwd)"

cp "$root/LICENSE" "$root/packaging/pypi/LICENSE"
compat=()
if [ "$#" -gt 0 ]; then
  compat=(--compatibility "$@")
fi
(cd "$root/packaging/pypi" && uvx --from maturin==1.16.0 maturin build --release --locked --target "$target" ${compat[@]+"${compat[@]}"} --auditwheel skip -o "$out")
rm -f "$root/packaging/pypi/LICENSE"

check="$(mktemp -d)"
trap 'rm -rf "$check"' EXIT
shopt -s nullglob
for wheel in "$out"/*.whl; do
  ls -l "$wheel"
  uv run --no-project python -c 'import sys, zipfile; zipfile.ZipFile(sys.argv[1]).extractall(sys.argv[2])' "$wheel" "$check"
  if ! find "$check" -path '*dist-info/licenses/LICENSE' | grep -q .; then
    echo "$wheel has no LICENSE" >&2
    exit 1
  fi
  bin="$(find "$check" -path '*.data/scripts/lazy-ecs*' | head -n 1)"
  chmod +x "$bin"
  "$bin" --version
done
