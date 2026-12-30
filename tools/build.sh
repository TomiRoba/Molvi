#!/bin/sh
# Сборка установщика. Нужны Rust (x86_64-pc-windows-gnu), Node и w64devkit в .tools/w64devkit
# (в его lib должен лежать пустой libgcc_eh.a: ar rcs lib/libgcc_eh.a).
# Ключ подписи обновлений хранится вне репозитория: MOLVI_KEY или ~/Molvi-update-key/molvi.key.
set -e
cd "$(dirname "$0")/.."
export PATH="$PWD/.tools/w64devkit/bin:$PATH"
export TAURI_SIGNING_PRIVATE_KEY="$(cat "${MOLVI_KEY:-$USERPROFILE/Molvi-update-key/molvi.key}")" TAURI_SIGNING_PRIVATE_KEY_PASSWORD=""
python -I tools/licenses.py
npx tauri build --target x86_64-pc-windows-gnu "$@"
