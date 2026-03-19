#!/usr/bin/env bash
set -euo pipefail

if [[ "${PBS_RUN_LIVE_WRITE:-}" != "1" ]]; then
  echo "PBS_RUN_LIVE_WRITE=1 is required"
  exit 1
fi

PBS_WRITE_TEST_DATASTORE="${PBS_WRITE_TEST_DATASTORE:-testing}"

if [[ -z "${PBS_WRITE_TEST_HOST:-}" || -z "${PBS_WRITE_TEST_FINGERPRINT:-}" || -z "${PBS_WRITE_TEST_TOKEN_ID:-}" || -z "${PBS_WRITE_TEST_TOKEN_SECRET:-}" ]]; then
  echo "missing PBS_WRITE_TEST_* variables"
  exit 1
fi

if [[ "${PBS_WRITE_TEST_DATASTORE}" != "testing" && "${PBS_ALLOW_NON_TESTING_WRITE_TESTS:-}" != "1" ]]; then
  echo "refusing to target datastore ${PBS_WRITE_TEST_DATASTORE} without PBS_ALLOW_NON_TESTING_WRITE_TESTS=1"
  exit 1
fi

cd "$(dirname "$0")/.."
export PBS_RUN_LIVE_TESTS=1
export PBS_WRITE_TEST_DATASTORE
~/.cargo/bin/cargo test -p pbs-compat --test live_write_pbs -- --ignored --nocapture
