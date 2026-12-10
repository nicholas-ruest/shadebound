#!/usr/bin/env bash
set -euo pipefail
cargo run --locked --quiet --release --bin benchmark | diff -u evidence/frontier-result.json -
if cmp -s evidence/frontier-preregistration.json evidence/frontier-result.json; then
  echo "selection and evaluation evidence must be separate" >&2
  exit 1
fi
