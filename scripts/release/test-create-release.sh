#!/usr/bin/env bash
# Runs create-release.sh against a stub gh for every release state. No network.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

mkdir "$work/bin"
cat >"$work/bin/gh" <<'STUB'
#!/usr/bin/env bash
echo "$*" >>"$GH_CALLS"
if [ "$1 $2" = "release view" ]; then
  echo "$GH_VIEW_OUTPUT"
  exit "$GH_VIEW_STATUS"
fi
STUB
chmod +x "$work/bin/gh"

tier1="aarch64-apple-darwin x86_64-unknown-linux-musl aarch64-unknown-linux-musl"
fill() {
  rm -rf "$work/dist"
  mkdir "$work/dist"
  for target in "$@"; do
    touch "$work/dist/lazy-ecs-$target.tar.gz" "$work/dist/lazy-ecs-$target.tar.gz.sha256"
  done
}

# run <view output> <view status>: sets $status and leaves the gh calls in $work/calls
run() {
  : >"$work/calls"
  status=0
  PATH="$work/bin:$PATH" GH_CALLS="$work/calls" GH_VIEW_OUTPUT="$1" GH_VIEW_STATUS="$2" \
    GITHUB_REPOSITORY=example/repo "$here/create-release.sh" v1.0.0 "$work/dist" >"$work/out" 2>&1 || status=$?
}

fail() {
  echo "FAIL: $1" >&2
  cat "$work/out" "$work/calls" >&2
  exit 1
}

called() { grep -q "^release $1" "$work/calls"; }

# shellcheck disable=SC2086
fill $tier1
run "release not found" 1
if ! { [ "$status" -eq 0 ] && called create && ! called delete; }; then fail "no release: create"; fi
[ "$(grep '^release create' "$work/calls" | grep -o 'lazy-ecs-[^ ]*' | wc -l | tr -d ' ')" -eq 6 ] || fail "no release: six assets"

run "false" 0
if ! { [ "$status" -eq 0 ] && ! called create && ! called delete; }; then fail "published: left alone"; fi

run "true" 0
if ! { [ "$status" -eq 0 ] && called delete && called create; }; then fail "draft: delete then create"; fi
! grep -q -- "--cleanup-tag" "$work/calls" || fail "draft: the tag is kept"

run "HTTP 502: upstream route not found" 1
if ! { [ "$status" -ne 0 ] && ! called create; }; then fail "other error: stop"; fi

fill aarch64-apple-darwin x86_64-unknown-linux-musl
run "release not found" 1
if ! { [ "$status" -ne 0 ] && ! called create && ! called delete; }; then fail "missing tier 1 asset: stop before gh"; fi

rm -rf "$work/dist"
run "true" 0
if ! { [ "$status" -ne 0 ] && ! called create && ! called delete; }; then fail "no dist: stop before gh"; fi

echo "create-release.sh: all cases pass"
