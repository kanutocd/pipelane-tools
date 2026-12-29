#!/usr/bin/env sh
set -eu
cd "$(dirname "$0")/.."
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps
cargo build --locked --workspace
PATH="${CARGO_TARGET_DIR:-$PWD/target}/debug:$PATH" sh examples/gharchive/test.sh
PATH="${CARGO_TARGET_DIR:-$PWD/target}/debug:$PATH" sh examples/openssh/test.sh
PATH="${CARGO_TARGET_DIR:-$PWD/target}/debug:$PATH" sh examples/nasa-http/test.sh
# Git for Windows may have `python` only.
python=$(command -v python3 || command -v python)
PATH="${CARGO_TARGET_DIR:-$PWD/target}/debug:$PATH" "$python" scripts/check_docs.py
