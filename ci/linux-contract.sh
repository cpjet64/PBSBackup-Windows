#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
~/.cargo/bin/cargo test --quiet
