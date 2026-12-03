#!/usr/bin/env bash
# Usage: generate-formula.sh <version> <target>=<sha256>...
# Prints Formula/lazy-ecs.rb. aarch64-apple-darwin, x86_64-unknown-linux-musl and
# aarch64-unknown-linux-musl are required; x86_64-apple-darwin is optional (tier 2 target).
set -euo pipefail

version="${1:?usage: generate-formula.sh <version> <target>=<sha256>...}"
shift

pairs=("$@")

sha_of() {
  for pair in "${pairs[@]}"; do
    if [ "${pair%%=*}" = "$1" ]; then
      echo "${pair#*=}"
    fi
  done
}

for target in aarch64-apple-darwin x86_64-unknown-linux-musl aarch64-unknown-linux-musl; do
  if [[ ! "$(sha_of "$target")" =~ ^[0-9a-f]{64}$ ]]; then
    echo "missing or malformed sha256 for $target" >&2
    exit 1
  fi
done

base="https://github.com/vertti/lazy-ecs/releases/download/v$version"

block() {
  printf '      url "%s/lazy-ecs-%s.tar.gz"\n      sha256 "%s"\n' "$base" "$1" "$(sha_of "$1")"
}

cat <<EOF
class LazyEcs < Formula
  desc "Interactive terminal UI for navigating AWS ECS clusters"
  homepage "https://github.com/vertti/lazy-ecs"
  version "$version"
  license "Apache-2.0"

  on_macos do
    on_arm do
$(block aarch64-apple-darwin)
    end
EOF

if [ -n "$(sha_of x86_64-apple-darwin)" ]; then
  cat <<EOF
    on_intel do
$(block x86_64-apple-darwin)
    end
EOF
fi

cat <<EOF
  end

  on_linux do
    on_arm do
$(block aarch64-unknown-linux-musl)
    end
    on_intel do
$(block x86_64-unknown-linux-musl)
    end
  end

  def install
    bin.install "lazy-ecs"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/lazy-ecs --version")
  end
end
EOF
