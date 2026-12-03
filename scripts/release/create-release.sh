#!/usr/bin/env bash
# Usage: create-release.sh <tag> <dist-dir>
# Needs GH_TOKEN and GITHUB_REPOSITORY. A published release for the tag is left alone;
# a draft is deleted (the tag is kept) and created again.
set -euo pipefail

tag="${1:?usage: create-release.sh <tag> <dist-dir>}"
dist="${2:?usage: create-release.sh <tag> <dist-dir>}"
here="$(dirname "$0")"

listing=$("$here/collect-assets.sh" "$dist")
assets=()
while IFS= read -r asset; do
  assets+=("$asset")
done <<<"$listing"

if state=$(gh release view "$tag" --repo "$GITHUB_REPOSITORY" --json isDraft --jq .isDraft 2>&1); then
  if [ "$state" = "false" ]; then
    echo "release $tag is already published"
    exit 0
  fi
  echo "release $tag is a draft, deleting it"
  gh release delete "$tag" --repo "$GITHUB_REPOSITORY" --yes
elif [ "$state" != "release not found" ]; then
  echo "$state" >&2
  exit 1
fi

flags=()
if [[ "$tag" == *-* ]]; then
  flags+=(--prerelease)
fi
gh release create "$tag" "${assets[@]}" --repo "$GITHUB_REPOSITORY" --verify-tag --generate-notes ${flags[@]+"${flags[@]}"}
