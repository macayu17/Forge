#!/usr/bin/env bash
#
# scripts/build-npm-packages.sh
#
# Cross-compile forge-cli and forge-tui for every platform published
# to npm and copy the resulting binaries into the matching
# `npm/platforms/forge-<name>/bin/` directory.
#
# Requirements:
#   - rustup with the relevant targets installed (one-time setup)
#   - cross (or rustc) to build the musl target on Linux
#   - bash 4+ (uses arrays)
#
# Usage:
#   scripts/build-npm-packages.sh
#
# Env overrides:
#   TARGETS      space-separated list of (triple) targets to build
#                (default: all 7 platform triples)
#   SKIP_CLI=1  skip building the CLI binaries
#   SKIP_TUI=1  skip building the TUI binaries
#   DRY_RUN=1   print commands instead of running them
#   CARGO_BUILDER=cross|cargo   build command (default: cargo)
#
# The script is idempotent: re-running it overwrites the binaries
# in the platform package directories. CI is expected to run it
# once per release; local developers usually only need it for the
# triple they are testing.
#
# Exit codes:
#   0  all targets built successfully
#   1  at least one cargo build failed
#   2  prerequisite missing (e.g. rustup target not installed)

set -euo pipefail

# ---------------------------------------------------------------------------
# Configuration
# ---------------------------------------------------------------------------

# (display label, rustup target triple, binary extension-with-or-without-dot)
PLATFORMS=(
  "win32-x64       x86_64-pc-windows-msvc      .exe"
  "win32-arm64     aarch64-pc-windows-msvc     .exe"
  "darwin-x64      x86_64-apple-darwin         "
  "darwin-arm64    aarch64-apple-darwin        "
  "linux-x64-gnu   x86_64-unknown-linux-gnu    "
  "linux-x64-musl  x86_64-unknown-linux-musl   "
  "linux-arm64-gnu aarch64-unknown-linux-gnu   "
)

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIST_DIR="$REPO_ROOT/target/dist"
PLATFORMS_DIR="$REPO_ROOT/npm/platforms"

# Binaries we publish. Each entry is "scope:cargo-bin-name:npm-binary-name"
# where:
#   scope         = cli | tui
#   cargo-bin     = name of the [[bin]] in the workspace Cargo.toml
#   npm-binary    = the file name that ends up in the platform package
BINARIES=(
  "cli:forge:forge"
  "tui:forge-tui:forge-tui"
)

log()  { printf '\033[1;34m[build-npm]\033[0m %s\n' "$*"; }
warn() { printf '\033[1;33m[build-npm]\033[0m %s\n' "$*" >&2; }
err()  { printf '\033[1;31m[build-npm]\033[0m %s\n' "$*" >&2; }
run()  {
  if [[ "${DRY_RUN:-0}" == "1" ]]; then
    printf '  DRY-RUN: %s\n' "$*"
  else
    "$@"
  fi
}

# ---------------------------------------------------------------------------
# Preflight
# ---------------------------------------------------------------------------

BUILDER="${CARGO_BUILDER:-cargo}"

command -v cargo >/dev/null 2>&1 || { err "cargo not found in PATH"; exit 2; }
command -v rustup >/dev/null 2>&1 || { err "rustup not found in PATH"; exit 2; }
command -v "$BUILDER" >/dev/null 2>&1 || { err "$BUILDER not found in PATH"; exit 2; }

# ---------------------------------------------------------------------------
# Ensure all required targets are installed. We install on the fly so
# a fresh checkout can build straight away. CI should cache these.
# ---------------------------------------------------------------------------

if [[ -n "${TARGETS:-}" ]]; then
  read -r -a REQUESTED_TARGETS <<< "$TARGETS"
else
  REQUESTED_TARGETS=()
fi

target_enabled() {
  local triple="$1"
  if [[ ${#REQUESTED_TARGETS[@]} -eq 0 ]]; then return 0; fi
  for requested in "${REQUESTED_TARGETS[@]}"; do
    if [[ "$requested" == "$triple" ]]; then return 0; fi
  done
  return 1
}

log "Ensuring rustup targets are installed..."
for entry in "${PLATFORMS[@]}"; do
  read -r _ triple ext <<< "$entry"
  target_enabled "$triple" || continue
  if ! rustup target list --installed | grep -q "^${triple}$"; then
    log "  installing target $triple"
    run rustup target add "$triple"
  fi
done

# ---------------------------------------------------------------------------
# Build + copy loop
# ---------------------------------------------------------------------------

FAILED=()
for entry in "${PLATFORMS[@]}"; do
  read -r label triple ext <<< "$entry"
  target_enabled "$triple" || continue

  for bin in "${BINARIES[@]}"; do
    IFS=':' read -r scope cargo_bin npm_bin <<< "$bin"
    if [[ "$scope" == "cli" && "${SKIP_CLI:-0}" == "1" ]]; then continue; fi
    if [[ "$scope" == "tui" && "${SKIP_TUI:-0}" == "1" ]]; then continue; fi

    log "Building $cargo_bin for $triple..."
    out_dir="$DIST_DIR/$triple"
    mkdir -p "$out_dir"
    if ! run "$BUILDER" build \
          --release \
          --target "$triple" \
          --bin "$cargo_bin" \
          --target-dir "$out_dir"; then
      FAILED+=("$scope $triple")
      continue
    fi

    src="$out_dir/release/$cargo_bin$ext"
    platform_pkg="$PLATFORMS_DIR/forge-${scope}-${label}"
    dest="$platform_pkg/bin/${npm_bin}${ext}"
    if [[ "${DRY_RUN:-0}" == "1" ]]; then
      log "  -> $dest"
      continue
    fi

    if [[ ! -f "$src" ]]; then
      err "expected binary at $src after build, not found"
      FAILED+=("$scope $triple (missing artifact)")
      continue
    fi

    if [[ ! -d "$platform_pkg" ]]; then
      err "platform package directory missing: $platform_pkg"
      err "did you forget to scaffold it? (See npm/platforms/.)"
      FAILED+=("$scope $triple (no platform package dir)")
      continue
    fi

    log "  -> $dest"
    run cp "$src" "$dest"
  done
done

# ---------------------------------------------------------------------------
# Summary
# ---------------------------------------------------------------------------

if [[ ${#FAILED[@]} -gt 0 ]]; then
  err "the following (scope, target) builds failed:"
  for f in "${FAILED[@]}"; do
    err "  - $f"
  done
  exit 1
fi

log "all targets built. Next: run scripts/publish-npm.sh"
