#!/usr/bin/env bash
set -euo pipefail

output="${1:-dist/pbsbackup-windows-src.tar.gz}"
mkdir -p "$(dirname "$output")"

tar \
  --exclude='./target' \
  --exclude='./dist' \
  --exclude='./.git' \
  -czf "$output" \
  .

echo "$output"
