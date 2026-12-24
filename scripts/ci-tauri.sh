#!/usr/bin/env bash
# Install the official CLI matching Cargo.lock on GitHub-hosted runners.
set -euo pipefail
case "$RUNNER_OS-$RUNNER_ARCH" in
  macOS-ARM64) archive=aarch64-apple-darwin.zip; sha=226c0e0983c7f94df459997f673a8a118c63771b0175f6acf5a21b9307f2f468 ;;
  macOS-X64) archive=x86_64-apple-darwin.zip; sha=e6e9fbb485e76150007e0977da7739195d1ff001b1eb9d0c59449871db4f9bc7 ;;
  Windows-X64) archive=x86_64-pc-windows-msvc.zip; sha=b4ecddd30c3150e0c9ca829a2b65d8c56e03adfb94bb9bb2437cafb2c0b32f3c ;;
  Linux-X64) archive=x86_64-unknown-linux-gnu.tgz; sha=a7ce5f42f83c7c6d943b64497969a36d496ca7a10f5be1c4e231e4c29684a245 ;;
  *) echo "Unsupported runner: $RUNNER_OS-$RUNNER_ARCH" >&2; exit 1 ;;
esac
cd "$(mktemp -d)"
curl -fsSL --retry 3 -o "$archive" "https://github.com/tauri-apps/tauri/releases/download/tauri-cli-v2.13.1/cargo-tauri-$archive"
if command -v sha256sum >/dev/null; then
  echo "$sha  $archive" | sha256sum -c -
else
  echo "$sha  $archive" | shasum -a 256 -c -
fi
mkdir -p "$HOME/.cargo/bin"
case "$archive" in
  *-windows-msvc.zip)
    # Git Bash on hosted Windows runners does not ship unzip.
    python -m zipfile -e "$archive" .
    cp cargo-tauri.exe "$HOME/.cargo/bin/"
    ;;
  *.zip) unzip -q "$archive" ;;
  *.tgz) tar -xzf "$archive" ;;
esac
if [[ "$RUNNER_OS" != Windows ]]; then
  install -m 755 cargo-tauri "$HOME/.cargo/bin/"
fi
cargo tauri --version
