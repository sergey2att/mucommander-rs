#!/usr/bin/env bash
# Coverage gate (R3): 100 % функций, >= 95 % строк по всему workspace.
#
# Требуется cargo-llvm-cov (компонент llvm-tools-preview закреплён в rust-toolchain.toml):
#   cargo install cargo-llvm-cov
set -euo pipefail
cd "$(dirname "$0")/.."

if ! command -v cargo-llvm-cov >/dev/null 2>&1; then
    echo "error: cargo-llvm-cov не установлен (cargo install cargo-llvm-cov)" >&2
    exit 1
fi

# crates/mc-gui/src/main.rs — обвязка eframe (окно + wgpu): без дисплея и
# GPU не исполняется, исключена по waiver (docs/waivers.md); вся логика GUI
# тестируется в библиотеке mc_gui.
cargo llvm-cov --workspace --all-targets --fail-under-functions 100 --fail-under-lines 95 \
    --ignore-filename-regex 'crates/mc-gui/src/main\.rs$' "$@"
