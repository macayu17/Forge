# `@forge-agent/*` npm packages

This directory contains the source for the FORGE npm distribution:

- `npm/forge-cli/` — `@forge-agent/cli`, the thin IPC CLI shipped in
  AGENTS.md as `forge` on `PATH`.
- `npm/forge-tui/` — `@forge-agent/tui`, the keyboard-driven terminal
  interface shipped as `forge-tui` on `PATH`.
- `npm/platforms/forge-<cli|tui>-<platform>/` — one wrapper package
  per platform triple. Each contains the prebuilt Rust binary.

The root package's `install.js` detects the host
(`process.platform` + `process.arch`) and copies the matching
platform binary into `bin/`. This is the same pattern that
`@biomejs/biome`, `@swc/core`, and other Rust-backed npm tools use.

## Layout

```
npm/
  forge-cli/         # @forge-agent/cli
    package.json     # bin: { "forge": "./bin/forge" }
    install.js       # postinstall hook
    tests/           # install.test.js — smoke test for install.js
  forge-tui/         # @forge-agent/tui  (same pattern, binary: forge-tui)
  platforms/
    forge-cli-darwin-arm64/      # macOS Apple Silicon
    forge-cli-darwin-x64/        # macOS Intel
    forge-cli-linux-arm64-gnu/   # Linux arm64
    forge-cli-linux-x64-gnu/     # Linux x64 (glibc)
    forge-cli-linux-x64-musl/    # Linux x64 (musl / Alpine)
    forge-cli-win32-arm64/       # Windows arm64
    forge-cli-win32-x64/         # Windows x64
    forge-tui-*/                 # same matrix for the TUI binary
```

## Build + publish

```bash
# 1. Build every platform binary and drop it into the matching
#    npm/platforms/.../bin/ directory.
scripts/build-npm-packages.sh

# 2. Dry-run the publish (no registry push).
scripts/publish-npm.sh --dry-run

# 3. Real publish. Platform packages go up first; the root
#    packages go up last.
scripts/publish-npm.sh
```

CI does this on every `v*` tag push via
`.github/workflows/release-npm.yml`. The CI workflow also runs the
end-to-end `npx @forge-agent/cli forge doctor` smoke test on
Linux x64 and Windows x64.

## Versioning

`@forge-agent/cli`, `@forge-agent/tui`, and every `forge-*-*`
platform package share the same `version` field. The version is
sourced from `Cargo.toml` `[workspace.package].version` so a
single edit propagates to all 16 packages. PRD NFR-20 requires
that the TUI, CLI, GUI, and daemon always publish at the same
semver, and this layout is what keeps the four artifacts in lockstep.

## Why the platform packages are separate

npm installs `optionalDependencies` only on matching
`os`/`cpu`. By publishing the binaries as `@forge-agent/cli-linux-x64-gnu`
etc., a Linux x64 user downloads only the one platform binary
they need, and a user on a triple we have not yet published is
not blocked — their `npm install` succeeds, and `install.js`
exits 0 with a warning. (We do not want to fail the install just
because the user is on an unusual platform.)