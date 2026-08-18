#!/usr/bin/env node
//
// install.js - postinstall hook for @forge-agent/tui.
//
// Resolves the platform-specific optional dependency that matches
// the current `process.platform` + `process.arch` and copies its
// bundled `forge` (or `forge.exe`) binary into this package's
// `bin/` directory. The binary is then on PATH for `forge` once
// the root package is installed.
//
// On unsupported platforms the script exits 0 with a warning so the
// package can still be installed (a common need for CI matrix
// runners on architectures we do not yet publish for).
//
// Behavior summary:
// 1. Map `process.platform` + `process.arch` to a known platform
//    package name from the `optionalDependencies` list in
//    package.json. If no mapping exists, print a warning and exit 0.
// 2. Read the platform package from `node_modules/<name>/package.json`
//    and resolve its `bin` field.
// 3. Copy the binary into `<this>/bin/forge` (or `forge.exe` on
//    Windows), preserving the executable bit on POSIX.
// 4. If the copy fails for any reason, print a warning and exit 0
//    so a broken install does not break `npm install` of a
//    consumer's dependencies.
//

const fs = require("fs");
const path = require("path");

// Each entry maps (platform, arch) -> the optional dep name.
// Keep in sync with `optionalDependencies` in package.json.
const PLATFORM_PACKAGES = {
  "darwin-arm64": "@forge-agent/tui-darwin-arm64",
  "darwin-x64": "@forge-agent/tui-darwin-x64",
  "linux-arm64-gnu": "@forge-agent/tui-linux-arm64-gnu",
  "linux-x64-gnu": "@forge-agent/tui-linux-x64-gnu",
  "linux-x64-musl": "@forge-agent/tui-linux-x64-musl",
  "win32-arm64": "@forge-agent/tui-win32-arm64",
  "win32-x64": "@forge-agent/tui-win32-x64",
};

// The binary name to expose on PATH.
const BIN_NAME = process.platform === "win32" ? "forge-tui.exe" : "forge-tui";

function detect() {
  const platform = process.platform;
  const arch = process.arch;
  if (platform === "linux") {
    // We publish both gnu and musl variants for x64. For arm64 only
    // the gnu variant is published. We cannot reliably detect musl
    // from process info, so default to gnu and let users override
    // with `npm_config_forge_target=linux-x64-musl` if they need it.
    if (arch === "x64") {
      const override = process.env.npm_config_forge_target;
      if (override === "linux-x64-musl") {
        return "linux-x64-musl";
      }
      return "linux-x64-gnu";
    }
    if (arch === "arm64") {
      return "linux-arm64-gnu";
    }
  }
  if (platform === "darwin" && (arch === "arm64" || arch === "x64")) {
    return `${platform}-${arch}`;
  }
  if (platform === "win32" && (arch === "arm64" || arch === "x64")) {
    return `${platform}-${arch}`;
  }
  return null;
}

function main() {
  const key = detect();
  if (key === null) {
    console.warn(
      `[forge-agent/tui] Unsupported platform ${process.platform}/${process.arch}; skipping binary install. ` +
        `Open an issue at https://github.com/forge-agent/forge/issues if you need this platform.`,
    );
    return;
  }

  const pkgName = PLATFORM_PACKAGES[key];
  if (!pkgName) {
    console.warn(
      `[forge-agent/tui] No optional dependency for ${key}; skipping binary install.`,
    );
    return;
  }

  // Locate the platform package. npm places it in one of two locations:
  //   1. nested:  this/node_modules/<pkgName>  (install-links=false, the default)
  //   2. hoisted: root/node_modules/<pkgName> where root is the first
  //      node_modules ancestor. Because pkgName starts with the scope
  //      (e.g. @forge-agent/tui-win32-x64), npm stores it at
  //      root/node_modules/@forge-agent/tui-win32-x64, so the path
  //      from this is just this/../node_modules/<pkgName> (one level up).
  const thisDir = __dirname;
  // Split the scoped package name so path.join does not
  // misinterpret the / as a path separator. The package
  // name is always @scope/name so we split into two parts.
  const slashIdx = pkgName.indexOf("/");
  const scope = pkgName.slice(0, slashIdx);
  const shortName = pkgName.slice(slashIdx + 1);
  // Two candidate locations for the platform package:
  //  1. Nested: <this>/node_modules/<scope>/<shortName>
  //     (install-links=false; common in CI / monorepos)
  //  2. Hoisted: root/node_modules/<scope>/<shortName> where
  //     root is the first node_modules ancestor of this
  //     package. From this=root/node_modules/@scope/this
  //     we go up TWO levels to root and then down again.
  const candidates = [
    path.join(thisDir, "node_modules", scope, shortName),
    path.join(thisDir, "..", "..", "..", "node_modules", scope, shortName),
  ];
  let platformDir = null;
  for (const dir of candidates) {
    if (fs.existsSync(path.join(dir, "package.json"))) {
      platformDir = dir;
      break;
    }
  }
  if (platformDir === null) {
    console.warn(
      `[forge-agent/tui] Optional dependency ${pkgName} was not installed; the binary will not be available. ` +
        `This usually means the registry does not have a build for ${key} yet.`,
    );
    return;
  }

  const platformPkg = JSON.parse(
    fs.readFileSync(path.join(platformDir, "package.json"), "utf8"),
  );
  const platformBinRel = platformPkg.bin && (typeof platformPkg.bin === "string"
    ? platformPkg.bin
    : platformPkg.bin["forge-tui"]);
  if (!platformBinRel) {
    console.warn(
      `[forge-agent/tui] Platform package ${pkgName} has no "forge-tui" bin field; skipping.`,
    );
    return;
  }

  const src = path.join(platformDir, platformBinRel);
  const binDir = path.join(thisDir, "bin");
  fs.mkdirSync(binDir, { recursive: true });
  const dest = path.join(binDir, BIN_NAME);

  // Copy. Use a fresh copy each time the install script runs
  // (re-install / upgrade) so the binary is not stale.
  fs.copyFileSync(src, dest);
  if (process.platform !== "win32") {
    fs.chmodSync(dest, 0o755);
  }
  console.log(`[forge-agent/tui] Installed ${BIN_NAME} (${key}) -> ${dest}`);
}

try {
  main();
} catch (e) {
  // A failed postinstall should not break `npm install` of consumer
  // packages, so exit 0 with a clear warning. The CLI is also
  // available as a Cargo crate; users on broken platforms can
  // fall back to that.
  console.warn(
    `[forge-agent/tui] postinstall failed: ${e && e.message ? e.message : e}. ` +
      `You can still use the CLI by running the binary directly from ${path.join(__dirname, "node_modules")}.`,
  );
}