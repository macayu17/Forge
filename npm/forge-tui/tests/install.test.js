//! Smoke test for the npm/forge-cli install.js script.
//!
//! Builds a fake optional-dependency tree on disk (one platform
//! package with a stub `forge` binary) and runs install.js against
//! it. After install, the stub binary must exist in `bin/forge` (or
//! `bin/forge.exe` on Windows) and match the source bytes; on POSIX
//! the executable bit must also be set.
//!
//! Run with: `node tests/install.test.js` from `npm/forge-tui/`.
//! Exit code 0 = all checks passed.

'use strict';
const fs = require('fs');
const os = require('os');
const path = require('path');
const { execFileSync } = require('child_process');

function makeStubBinary() {
  // Small POSIX shell script that exits 0. On Windows a fake PE
  // header (we do not need to run the binary to verify install).
  if (process.platform === 'win32') {
    return Buffer.from('MZ\x90\x00');
  }
  return Buffer.from('#!/bin/sh\nexit 0\n', 'utf8');
}

function run() {
  const tmpRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'forge-install-test-'));
  const binName = process.platform === 'win32' ? 'forge-tui.exe' : 'forge-tui';
  const stubBinary = makeStubBinary();

  // 1. Build a fake platform package under <tmpRoot>/node_modules/@forge-agent/tui-win32-x64
  //    with a stub binary at bin/<binName> and a package.json that
  //    matches the real layout.
  const platformDir = path.join(tmpRoot, 'node_modules', '@forge-agent', 'tui-win32-x64');
  fs.mkdirSync(path.join(platformDir, 'bin'), { recursive: true });
  const stubDest = path.join(platformDir, 'bin', binName);
  fs.writeFileSync(stubDest, stubBinary);
  if (process.platform !== 'win32') {
    fs.chmodSync(stubDest, 0o755);
  }
  fs.writeFileSync(
    path.join(platformDir, 'package.json'),
    JSON.stringify({
      name: '@forge-agent/tui-win32-x64',
      version: '0.1.0',
      bin: { 'forge-tui': 'bin/' + binName },
    }),
  );

  // 2. Copy install.js and package.json into the fake "this package"
  //    location. install.js reads __dirname to find its platform
  //    package, so it must run from there.
  const thisDir = path.join(tmpRoot, 'node_modules', '@forge-agent', 'tui');
  fs.mkdirSync(thisDir, { recursive: true });
  fs.copyFileSync(path.resolve(__dirname, '..', 'install.js'), path.join(thisDir, 'install.js'));
  fs.copyFileSync(path.resolve(__dirname, '..', 'package.json'), path.join(thisDir, 'package.json'));

  // 3. Run install.js. Capture stdout/stderr for diagnostics.
  let stdout = '';
  let stderr = '';
  try {
    stdout = execFileSync(process.execPath, [path.join(thisDir, 'install.js')], {
      stdio: ['ignore', 'pipe', 'pipe'],
    }).toString();
  } catch (e) {
    stderr = (e.stderr ? e.stderr.toString() : '') + '\nstdout: ' + (e.stdout ? e.stdout.toString() : '');
    console.error('install.js exited non-zero:\n' + stderr);
    process.exit(1);
  }

  // 4. Verify the stub binary now lives at <thisDir>/bin/forge.
  const installed = path.join(thisDir, 'bin', binName);
  if (!fs.existsSync(installed)) {
    console.error('expected installed binary at ' + installed + ' but it was not created');
    console.error('install.js stdout:\n' + stdout);
    process.exit(1);
  }
  const installedBytes = fs.readFileSync(installed);
  if (!installedBytes.equals(stubBinary)) {
    console.error('installed binary contents do not match the stub');
    process.exit(1);
  }
  if (process.platform !== 'win32') {
    const stat = fs.statSync(installed);
    if ((stat.mode & 0o100) === 0) {
      console.error('installed binary is not executable: mode=' + stat.mode.toString(8));
      process.exit(1);
    }
  }

  console.log('install.test.js: install.js successfully copied a stub binary into bin/');
  console.log('  from: ' + stubDest);
  console.log('  to:   ' + installed);
  console.log('  stdout: ' + stdout.trim());
}

run();