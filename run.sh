#!/bin/sh
set -eu
cd "$(dirname "$0")"
if command -v cargo >/dev/null 2>&1; then
  exec cargo run --release --locked
elif command -v rustup >/dev/null 2>&1; then
  toolbin=$(dirname "$(rustup which --toolchain stable cargo)")
  PATH="$toolbin:$PATH"
  export PATH
  exec "$toolbin/cargo" run --release --locked
else
  printf '%s\n' 'Install Rust 1.88+ (cargo), then run ./run.sh again.' >&2
  exit 1
fi
