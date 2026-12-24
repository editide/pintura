#!/usr/bin/env bash
# Builds Pintura in place and links it onto PATH. It serves interface/ from this checkout, so only changes to the Rust
# need a rebuild.
set -euo pipefail

repository="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
command_directory="${PINTURA_BIN_DIR:-${HOME}/.local/bin}"
export PATH="${PATH}:${HOME}/.cargo/bin"

if ! command -v cargo >/dev/null; then
  echo "Rust was not found on PATH or in ~/.cargo/bin; see https://rustup.rs." >&2
  exit 1
fi

(cd "${repository}" && cargo build --release --package pintura-cli)
mkdir -p "${command_directory}"
ln -sfn "${repository}/target/release/pintura" "${command_directory}/pintura"
"${command_directory}/pintura" --help >/dev/null

echo
echo "Installed ${command_directory}/pintura"
if [[ ":${PATH}:" != *":${command_directory}:"* ]]; then
  echo "Add ${command_directory} to PATH to run pintura from any directory."
fi
