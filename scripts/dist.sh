#!/usr/bin/env bash
# Build the Tauri desktop app and stage artifacts into dist/.
# Default: .app + bin only (no DMG / installer). Tauri always writes under
# target/release/bundle/; this script copies a stable layout:
#
#   dist/macos/ZM Universal Downloader.app
#   dist/bin/zm-shell
#   dist/ZM Universal Downloader_<version>_<arch>.dmg   # only with --dmg / WITH_DMG=1
#
# Usage:
#   ./scripts/dist.sh              # cargo tauri build --bundles app, then copy .app+bin
#   ./scripts/dist.sh --dmg        # also build/copy DMG (or: WITH_DMG=1 ./scripts/dist.sh)
#   ./scripts/dist.sh --copy-only  # copy existing release bundles only (no rebuild)
#   ./scripts/dist.sh --copy-only --dmg  # copy .app+bin+DMG if present
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TARGET="${CARGO_TARGET_DIR:-$ROOT/target}"
BUNDLE="$TARGET/release/bundle"
BIN="$TARGET/release/zm-shell"
DIST="$ROOT/dist"
PRODUCT="ZM Universal Downloader"
COPY_ONLY=0
WITH_DMG="${WITH_DMG:-0}"

for arg in "$@"; do
  case "$arg" in
    --copy-only) COPY_ONLY=1 ;;
    --dmg) WITH_DMG=1 ;;
    -h|--help)
      sed -n '2,14p' "$0" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *)
      echo "unknown option: $arg" >&2
      exit 2
      ;;
  esac
done

# Accept WITH_DMG=true / yes / 1
case "${WITH_DMG}" in
  1|true|TRUE|yes|YES) WITH_DMG=1 ;;
  *) WITH_DMG=0 ;;
esac

if [[ "$COPY_ONLY" -eq 0 ]]; then
  if [[ "$WITH_DMG" -eq 1 ]]; then
    echo "==> cargo tauri build --bundles app,dmg (apps/shell)"
    (cd "$ROOT/apps/shell" && cargo tauri build --ci --bundles app dmg)
  else
    echo "==> cargo tauri build --bundles app (apps/shell; skip DMG)"
    (cd "$ROOT/apps/shell" && cargo tauri build --ci --bundles app)
  fi
fi

APP="$BUNDLE/macos/${PRODUCT}.app"
if [[ ! -d "$APP" ]]; then
  echo "missing app bundle: $APP" >&2
  echo "run without --copy-only, or build first: (cd apps/shell && cargo tauri build --bundles app)" >&2
  exit 1
fi

DMG=""
if [[ "$WITH_DMG" -eq 1 ]]; then
  shopt -s nullglob
  DMGS=("$BUNDLE/dmg/${PRODUCT}_"*.dmg)
  if [[ ${#DMGS[@]} -eq 0 ]]; then
    echo "missing dmg under $BUNDLE/dmg/ (rebuild with --dmg, or unset --copy-only)" >&2
    exit 1
  fi
  # Prefer the newest dmg if several exist.
  IFS=$'\n' DMGS_SORTED=($(ls -t "${DMGS[@]}"))
  DMG="${DMGS_SORTED[0]}"
  shopt -u nullglob
fi

if [[ ! -x "$BIN" ]]; then
  echo "missing release binary: $BIN" >&2
  exit 1
fi

echo "==> staging into $DIST"
rm -rf "$DIST/macos" "$DIST/bin"
mkdir -p "$DIST/macos" "$DIST/bin"
# Drop stale packaged copies at dist root (keep unrelated files like notes).
rm -f "$DIST/${PRODUCT}_"*.dmg

ditto "$APP" "$DIST/macos/${PRODUCT}.app"
cp -f "$BIN" "$DIST/bin/zm-shell"
chmod +x "$DIST/bin/zm-shell"

if [[ -n "$DMG" ]]; then
  cp -f "$DMG" "$DIST/$(basename "$DMG")"
fi

echo
echo "dist ready:"
echo "  $DIST/macos/${PRODUCT}.app"
if [[ -n "$DMG" ]]; then
  echo "  $DIST/$(basename "$DMG")"
fi
echo "  $DIST/bin/zm-shell"
