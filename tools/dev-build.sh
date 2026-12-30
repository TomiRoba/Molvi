#!/bin/sh
# Быстрая сборка для проверки: звук из файла, упрощённая оптимизация.
cd "$(dirname "$0")/.." && PATH="$PWD/.tools/w64devkit/bin:$PATH"
CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 npx tauri build --no-bundle --config src-tauri/dev.json --target x86_64-pc-windows-gnu -- --target-dir ../target/dev --features testwav "$@"
