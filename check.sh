#!/usr/bin/env bash
# This script runs various CI-like checks in a convenient way.
# It deliberately duplicates the CI jobs in .github/workflows/rust.yml (check,
# wasm32 check, fmt, clippy, tests, trunk, actionlint/shellcheck) so the same
# gates can be run locally before pushing. CI runs the same steps as separate
# parallel jobs for speed; keep the two in sync when changing either.
set -eux

cargo check --quiet --workspace --all-targets --all-features
cargo check --quiet --workspace --all-features --lib --target wasm32-unknown-unknown
cargo fmt --all -- --check
cargo clippy --quiet --workspace --all-targets --all-features -- -D warnings -W clippy::all
cargo clippy --quiet --workspace --all-features --lib --target wasm32-unknown-unknown -- -D warnings -W clippy::all
cargo test --quiet --workspace --all-targets --all-features
cargo test --quiet --workspace --doc
trunk build
trunk build --release
actionlint .github/workflows/*.yml
shellcheck check.sh scripts/post_build.sh
