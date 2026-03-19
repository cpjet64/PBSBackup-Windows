#!/usr/bin/env bash
set -euo pipefail

cargo fmt --all --check
cargo check --workspace --all-targets
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo run -p agent-cli -- validate-winpe --config winpe/pbs-recovery.json.example
cargo run -p pbs-recover -- --help
