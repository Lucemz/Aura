#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
output=$(mktemp -d)
trap 'rm -rf "$output"' EXIT
swiftc -Onone -g -module-cache-path "$output/modules" tests/MacSmoke.swift \
  macos/Sources/Core/{AppConfig,CryptoUtils}.swift \
  macos/Sources/Services/{GoogleAuthService,AppleMusicService}.swift -o "$output/smoke"
"$output/smoke"
swiftc -Onone -g -module-cache-path "$output/modules" tests/ProgressBenchmark.swift -o "$output/benchmark"
node tests/benchmark.mjs "${1:-dist/assets}" "$output/progress.html"
"$output/benchmark" "$output/progress.html"
