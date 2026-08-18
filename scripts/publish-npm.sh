#!/usr/bin/env bash
#
# scripts/publish-npm.sh
#
# Publish every platform package under npm/platforms/ to the
# @forge-agent npm scope, then publish the two root packages
# (@forge-agent/cli and @forge-agent/tui).
#
# IMPORTANT: per npm semantics, every platform package MUST be
# published before either root package, because the root packages
# declare them in `optionalDependencies`. npm resolves optional
# dependencies by name and version, so a missing version will fail
# install in consumers.
#
# Requirements:
#   - npm CLI 9+ (older versions may not handle OIDC trusted publishing
#     the same way; for local publishing a long-lived NODE_AUTH_TOKEN
#     is required)
#   - The `npm/platforms/forge-*/bin/<binary>` files must exist;
#     run `scripts/build-npm-packages.sh` first.
#   - You must be a member of the `@forge-agent` npm org.
#
# Usage:
#   scripts/publish-npm.sh                # publish everything
#   scripts/publish-npm.sh --dry-run      # resolve + tar but do not push
#   scripts/publish-npm.sh --tag beta     # publish under a non-latest tag
#
# Env overrides:
#   NPM   path to the npm binary (default: npm from PATH)
#   DRY_RUN=1 / --dry-run   do not push to the registry
#   TAG   / --tag           npm dist-tag (default: latest)

set -euo pipefail

NPM_BIN="${NPM:-npm}"
REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PLATFORMS_DIR="$REPO_ROOT/npm/platforms"

# ---------------------------------------------------------------------------
# Args
# ---------------------------------------------------------------------------

DRY_RUN=0
TAG="latest"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --dry-run) DRY_RUN=1; shift ;;
    --tag)     TAG="$2"; shift 2 ;;
    --tag=*)   TAG="${1#*=}"; shift ;;
    -h|--help)
      sed -n '3,30p' "$0"
      exit 0
      ;;
    *) echo "unknown arg: $1" >&2; exit 64 ;;
  esac
done

# ---------------------------------------------------------------------------
# Preflight
# ---------------------------------------------------------------------------

command -v "$NPM_BIN" >/dev/null 2>&1 || {
  echo "publish-npm: $NPM_BIN not found in PATH" >&2
  exit 2
}

[[ -d "$PLATFORMS_DIR" ]] || {
  echo "publish-npm: platform packages dir missing: $PLATFORMS_DIR" >&2
  echo "did you run scripts/build-npm-packages.sh first?" >&2
  exit 2
}

# Sanity check: every platform package must have a binary in bin/.
# Catches the case where someone added a new platform but forgot to
# scaffold the binary.
log() { printf '\033[1;34m[publish-npm]\033[0m %s\n' "$*"; }
err() { printf '\033[1;31m[publish-npm]\033[0m %s\n' "$*" >&2; }
log "Verifying platform package binaries..."
missing=0
for pkg in "$PLATFORMS_DIR"/*/; do
  pkg_name=$(basename "$pkg")            # e.g. forge-cli-linux-x64-gnu
  bin_files=("$pkg"/bin/*)
  # Drop the .gitkeep entry from the file list
  bin_files=("${bin_files[@]/%/.gitkeep/}")
  if [[ ${#bin_files[@]} -eq 0 || ! -f "${bin_files[0]}" ]]; then
    err "  $pkg_name: no binary in bin/ (only .gitkeep or empty)"
    missing=$((missing + 1))
  fi
done
if [[ "$missing" -gt 0 ]]; then
  err "$missing platform package(s) are missing binaries. Aborting."
  err "Run scripts/build-npm-packages.sh to fill them in."
  exit 1
fi

# ---------------------------------------------------------------------------
# 1. Platform packages first. The root packages depend on these names+versions
#    being on the registry before their postinstall can resolve.
# ---------------------------------------------------------------------------

log "Publishing platform packages..."
pushd "$PLATFORMS_DIR" >/dev/null
for pkg in */; do
  pkg="${pkg%/}"
  log "  $pkg"
  if [[ "$DRY_RUN" == "1" ]]; then
    (cd "$pkg" && "$NPM_BIN" publish --dry-run --tag "$TAG")
  else
    (cd "$pkg" && "$NPM_BIN" publish --tag "$TAG" --access public)
  fi
done
popd >/dev/null

# ---------------------------------------------------------------------------
# 2. Root packages. They have no dependencies of their own (only the
#    optionalDependencies we just published) so order between them
#    does not matter; we publish in lexicographic order for predictability.
# ---------------------------------------------------------------------------

log "Publishing root packages..."
for root in "$REPO_ROOT/npm/forge-cli" "$REPO_ROOT/npm/forge-tui"; do
  log "  $(basename "$root")"
  if [[ "$DRY_RUN" == "1" ]]; then
    (cd "$root" && "$NPM_BIN" publish --dry-run --tag "$TAG")
  else
    (cd "$root" && "$NPM_BIN" publish --tag "$TAG" --access public)
  fi
done

log "Done. Consumers can now run:"
log "  npx @forge-agent/cli"
log "  npx @forge-agent/tui"