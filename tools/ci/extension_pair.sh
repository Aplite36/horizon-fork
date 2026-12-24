#!/usr/bin/env bash
# Builds the wasm mod of crates/horizon-mod-wasm/tests/extension-pair and the shared std, then runs the test that
# loads it beside a native mod.
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root"
rustup target add --toolchain stable wasm32-unknown-unknown
rustup component add --toolchain stable rust-src
cargo +stable build --locked -p cargo-horizon-mod
tool=${CARGO_TARGET_DIR:-$root/target}/debug/cargo-horizon-mod
std=$(mktemp -d)/horizon-wasm-std.wasm
# The test compiles while the wasm mod does, which has a target folder of its own.
cargo +stable test --locked -p horizon-mod-wasm --test extension_pair --no-run &
compile=$!
(cd crates/horizon-mod-wasm/tests/extension-pair && RUSTUP_TOOLCHAIN=stable "$tool" horizon-mod build --wasm)
RUSTUP_TOOLCHAIN=stable "$tool" horizon-mod wasm-std "$std"
wait "$compile"
HORIZON_WASM_EXTENSION_PAIR=$root/crates/horizon-mod-wasm/tests/extension-pair/target/horizon-mod/extension_wasm.hmod \
  HORIZON_WASM_STD=$std \
  cargo +stable test --locked -p horizon-mod-wasm --test extension_pair -- --nocapture 2>&1 | tee "$std.log"
# The test returns early, and so passes, when it is not given the two files.
! grep -q "^skipping:" "$std.log"
