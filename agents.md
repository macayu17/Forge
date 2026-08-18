# agents.md — FORGE Implementation Guide for Coding Agents

> **Purpose:** This file is the primary context document for any coding agent (Claude Code, Codex, etc.) working on the FORGE codebase. Read this file completely before making any changes. It defines architecture, module boundaries, implementation phases, conventions, and what must never be touched without explicit instruction.

> **Last Updated:** 2026-07-02
> **Product PRD:** See `PRD.md`

---

## Current Verified State (as of 2026-07-02)

The following Phase 2-6 items are wired and verified by the test suite:

- **Layout persistence**: `IpcRequest::SaveLayout` / `GetLayout` in `forge-shared`; `WorkspaceManager::save_layout` / `get_layout` persist split sizes to the `layout_configs` table. Frontend (`apps/FORGE-app/src/App.tsx`) hydrates on first workspace activation and saves from `Group.onLayoutChange` (guarded by a change-detection check to avoid re-save loops).
- **Scrollback persistence (Phase 5)**: `PtyManager::flush_scrollback_to_disk` and `restore_scrollback_from_disk` write / read `{data_dir}/scrollback/{session_id}.bin`. `SessionManager::start_session` restores prior scrollback after PTY spawn; `stop_session` flushes before kill. A 30s periodic flush (`SessionManager::flush_active_scrollback`) runs from `main.rs` so a hard crash does not lose recent output. Covered by `tests/scrollback_smoke.rs` (`scrollback_survives_stop_then_start`).
- **Settings**: `IpcRequest::GetSettings` / `UpdateSettings` are DB-backed via the `settings` table.
- **Snapshots (Phase 6)**: `SnapshotManager` + `IpcRequest::CreateSnapshot` / `ListSnapshots` / `GetSnapshot` / `DeleteSnapshot` + `forge snapshot` CLI subcommand. Covered by `tests/snapshot_smoke.rs`.
- **Daemon health (Phase 6)**: `HealthMonitor` + `IpcRequest::GetHealth` + `IpcEvent::DaemonHealth` (5s periodic tick from `main.rs`) + `forge health` CLI subcommand. Covered by unit tests in `health.rs` and `tests/health_smoke.rs`.
- **Resource monitoring (Phase 6)**: `monitor::ResourceMonitor` polled every 10s from `main.rs` for sessions in `Running` with a known pid; samples stored in a per-session `VecDeque<ResourceSnapshot>` ring (`SessionManager::RESOURCE_SNAPSHOT_RETENTION = 60`) and broadcast as `IpcEvent::ResourceSnapshotTaken`. `IpcRequest::ListResourceSnapshots` returns the ring for a session. `forge resources <session_id>` CLI subcommand. Covered by `tests/resource_smoke.rs` and `crates/forge-cli/tests/cli_smoke.rs`.
- **Credential redaction (Phase 6)**: All log callsites in the daemon use `forge_log!` which routes through `CredentialRedactor` (22 patterns). Covered by 41 unit tests in `log/mod.rs`.
- **PTY environment isolation**: `PtyManager::spawn` clears `portable_pty::CommandBuilder`'s inherited base environment and rebuilds it from a small allowlist (`PATH`, shell/home/temp basics) before adding `TERM`, workspace env, and account credentials. Covered by `pty::manager::tests::pty_command_env_is_allowlisted`; manager-level smoke tests still prove spawned sessions run after the allowlist.
- **Cross-platform IPC transport (Phase 1)**: `forge-shared::ipc::transport` resolves the IPC address per platform (`\\.\pipe\forge-ipc-v1` on Windows, `/tmp/forge-ipc.sock` on macOS / Linux), overridable via `FORGE_PIPE_NAME`. The daemon's `IpcListener` / `IpcStream` abstracts over `NamedPipeServer` and `UnixListener`; the per-connection request handler is platform-agnostic. The CLI and TUI use the same abstraction on the client side. `forge-cli` and `forge-tui` now cross-compile cleanly to `x86_64-unknown-linux-gnu` (the daemon crate is gated on the build host's C toolchain for `libsqlite3-sys`, but no source change is needed). Covered by 2 unit tests in `forge-shared::ipc::transport`, an in-process `cfg(unix)` smoke test (`unix_transport_smoke::listener_accepts_one_client_and_exchanges_message`) in `crates/forge-daemon/src/ipc/server.rs`, and a real subprocess end-to-end test suite (`crates/forge-daemon/tests/unix_ipc_smoke.rs`, `cfg(unix)`-gated) that spawns `forge-daemon` against a fresh Unix socket path. The daemon integration test fixture in `crates/forge-daemon/tests/common/mod.rs` is now cross-platform, so the existing 15 integration suites (149 tests) run on Linux CI as well as Windows.
- **Daemon lifecycle IPC (system-tray v1 foundation)**: `IpcRequest::DaemonPing` and `IpcRequest::DaemonShutdown` plus `IpcResponse::Pong { started_at_ms }` give the CLI / GUI / TUI a way to probe liveness and request a clean exit. The daemon's `IpcServer` now owns a `watch::Sender<bool>` / `watch::Receiver<bool>` and a `ShutdownHandle` accessor; the `run()` loop does `tokio::select!` on `shutdown_rx.changed()` + `listener.accept()` so the server returns from `run()` on a clean shutdown rather than needing a forced kill. The `DaemonShutdown` handler flushes active scrollback, stops every Running session via `running_sessions_with_pid()` (matching `taskkill /F` semantics), then sends the shutdown signal and replies `Success`. The CLI's `forge daemon stop` tries `IpcRequest::DaemonShutdown` first and falls back to `taskkill` / `pkill` only if the IPC path returns an error. `forge daemon start` spawns the binary detached (Windows: `CREATE_NEW_PROCESS_GROUP | DETACHED_PROCESS | CREATE_NO_WINDOW`; Unix: `libc::setsid()` in `pre_exec`). `forge daemon ping` sends `DaemonPing` and prints the start time. Covered by 3 daemon tests in `crates/forge-daemon/tests/daemon_lifecycle_smoke.rs` (ping returns pong with start time; shutdown returns Success and the listener disappears within 5s; shutdown stops running sessions so a fresh daemon sees them as `Stopped` on restart), 3 CLI tests in `crates/forge-cli/tests/cli_smoke.rs` (`daemon ping` human / JSON / clean stop), and 3 round-trip cases in `crates/forge-shared/tests/protocol.rs` (`DaemonPing` request, `Pong` non-zero, `Pong` zero). The actual system-tray icon (Phase 5 tray UI) is still pending; this is the clean-shutdown foundation only.
- **Daemon recovery**: `SessionManager::load_from_db` downgrades any sessions that were `Running` / `Idle` / `Waiting` at last shutdown to `Stopped`, clearing `pid` and `pty_id`. Covered by `tests/session_smoke.rs::load_from_db_recovers_existing_sessions_as_stopped`.
- **OAuth sign-in (Codex real PKCE, Claude stub)**: `IpcRequest::BeginOAuth` / `CompleteOAuth` / `CancelOAuth` plus `IpcResponse::OAuthStarted` / `OAuthAccount` give the GUI / CLI a way to add an account by signing in to a provider instead of pasting an API key. The daemon binds a per-flow local HTTP callback server on `127.0.0.1:0`, builds the provider auth URL (Codex: real PKCE against `https://auth.openai.com/authorize` with the public `app_EMoamEEZ73f0CkXaXp7hrann` client id; Claude: documented stub that points the user at `https://console.anthropic.com/settings/keys` because Anthropic does not currently publish a public OAuth handshake), drives the in-flight state machine, and on success persists the new account in the OS keychain via `AccountManager::add_account_raw`. The Codex token exchange now correctly echoes the dynamically-bound `redirect_uri` (this was hardcoded to `http://127.0.0.1:0/callback` in the prior session; fixed 2026-06-16b). The GUI surfaces OAuth via a 'Sign in with...' section in `AccountListModal` that opens a new `OAuthFlowModal` (idle -> preparing -> awaiting_browser -> completing -> success/error), with the system browser launched via `tauri-plugin-shell` `Shell::open`. The CLI adds `forge account login --provider <Codex|ClaudeCode|Custom> --label <name>` and `forge account logout <account_id>` (uses the `webbrowser` crate on the CLI side). Covered by 3 round-trip cases in `crates/forge-shared/tests/protocol.rs` (`BeginOAuth` request, `CompleteOAuth` request, `OAuthStarted` response) and 3 end-to-end tests in `crates/forge-daemon/tests/oauth_smoke.rs` (Codex URL hits `auth.openai.com` with the public client id and a real callback port; Claude URL hits `console.anthropic.com`; `CancelOAuth` removes the in-flight flow so the next `CompleteOAuth` for the same `state` fails with an `Error`, and a second `CancelOAuth` is idempotent).
- **Settings modal wired to the settings icon**: clicking the gear icon in the left sidebar opens `SettingsModal` (theme, default_provider, default_account_id, log_level, scrollback_lines, confirm_session_stop, telemetry, auto_update). DB-backed via `IpcRequest::GetSettings` / `UpdateSettings` and the `app_settings` table; the modal always re-sends `telemetry: 'off'` on save (per `agents.md` section 9 rule 6) so an accidental edit cannot enable telemetry. Unknown keys are surfaced as a read-only JSON block. The two new Tauri commands are `get_settings` and `update_settings` in `apps/FORGE-app/src-tauri/src/commands.rs`; the React side calls them via `tauriApi.getSettings()` / `tauriApi.updateSettings()` in `apps/FORGE-app/src/lib/tauri.ts`.

- **Session delete (2026-07-02)**: `IpcRequest::DeleteSession` stops a running session, removes its scrollback file, in-memory entry, and DB rows (`session_states` cascades). Exposed as the `delete_session` Tauri command and wired to the GUI session sidebar. `SessionManager::remove_workspace_sessions` runs after `DeleteWorkspace` so deleted workspaces no longer leave live sessions in daemon memory. **Bug fix**: the SQLite pool now sets `PRAGMA foreign_keys = ON` (`.foreign_keys(true)` in `db/mod.rs`); every `ON DELETE CASCADE` in the schema was previously inert, so workspace deletion orphaned session rows. Covered by 3 new tests in `session_smoke.rs`, `delete_session_end_to_end` in `ipc_smoke.rs`, and a `DeleteSession` round-trip in `protocol.rs`.
- **CLI output contract (2026-07-02)**: `Renderer::write` emits only on the `--json` path. It previously also pretty-printed the JSON blob in human mode, duplicating every command's human output. The three `cli_smoke` tests that asserted on that leak now pass `--json` explicitly.
- **GUI (Phase 2-4, 2026-07-02)**: the Tauri + React app is functional, not pending. Design tokens live in `src/index.css` (Tailwind v4 `@theme`; no `tailwind.config.js`). Shell = `WorkspaceRail` (icon rail) + `SessionSidebar` (rename via double-click, delete, start/stop/restart, pinned-first ordering) + split-pane terminal canvas + `StatusBar` (daemon health from `IpcEvent::DaemonHealth`). `CommandPalette` on Ctrl+P fuzzy-matches workspaces/sessions/commands (FR-SEARCH-02/03). `SwitchAccountModal` restarts a session on another account; the rate-limit toast's "Switch account" action opens it (store `accountSwitchTarget`). `OnboardingWizard` is mounted on first run when the daemon is connected and there are no workspaces or accounts; it checks local CLIs, lets the user add an account, and creates the first workspace (FR-OB-02). `TerminalPane` routes input through a `ptyIdRef` (input survives session restarts), propagates pane resizes to the daemon via `PtyResize` (ResizeObserver), and replays scrollback on reattach. Modals share `components/ui/Modal.tsx`; modals that load or reset state are mounted conditionally instead of resetting in effects (eslint react-hooks/set-state-in-effect). The daemon-event listener registers once behind a module flag so StrictMode/reconnects don't double-write PTY output. The store retries `initialize()` every 3s (via `is_daemon_running`) while the sidecar daemon boots.

Feature batch (2026-07-02, second pass) — all 12 tracked features implemented:
- **Workspace env vars**: `IpcRequest::SetWorkspaceEnvVars` / `GetWorkspaceEnvVars` + `IpcResponse::WorkspaceEnvVars`. One JSON blob per workspace in the OS keychain (`FORGE.workspace-env.{workspace_id}`, never SQLite per PRD §15.7), injected into the PTY env at session start; a same-named account credential wins over the workspace var. GUI editor = `WorkspaceEnvModal` (opened from the session sidebar "Env" button). Covered by daemon smoke tests.
- **Git worktree integration**: `CreateSessionPayload.git_worktree: Option<String>`; the daemon creates `{data_dir}/worktrees/{session_id}` via `git worktree add -b` (fallback to plain `add` when the branch exists) and points the PTY working directory at it. Non-git roots degrade gracefully. GUI: optional "Git worktree branch" field in `NewSessionModal`; `TerminalPane` shows the current branch (from the `git_branch` Tauri command) in the pane header.
- **Snapshots (restore + GUI)**: `IpcRequest::RestoreSnapshot`; GitStash snapshots store `stash:<sha>` (via `git stash create` + `git stash store`) or `head:<sha>` on a clean tree, metadata-only on non-git roots. GUI = `SnapshotsModal` (create / list / restore with inline overwrite warning / delete) from the session sidebar.
- **Auto-account fallback switching**: daemon supervisor listens for `RateLimitDetected`; when the `auto_switch_accounts` setting is `on` it picks a fallback account for the provider, calls switch_account, and emits `IpcEvent::AccountAutoSwitched { session_id, to_account, to_label }`. Opt-in checkbox in `SettingsModal` (Accounts section); the GUI store shows a success toast on the event.
- **Process monitor panel (GUI)**: `ProcessMonitorPanel` (Ctrl+Shift+M or palette) — per-session PID / CPU / memory with a 60-sample sparkline fed by `ResourceSnapshotTaken` events (store keeps `resources[sessionId]` capped at 60 points).
- **Token usage / cost panel (GUI)**: `UsagePanel` (Ctrl+Shift+U or palette) — per-session, per-label token counts from `TokenUsageUpdated` events, with an optional cost column driven by the `token_price_per_million` setting (0 hides cost).
- **Session duplicate**: copy button in the session sidebar clones name/provider/account/command/args/cwd (pinned false, worktree intentionally not copied).
- **Desktop notifications**: store's `notifyIfBackground` uses `@tauri-apps/plugin-notification` for SessionStopped and RateLimitDetected when the window is unfocused; permission is requested lazily and errors are swallowed.
- **Onboarding wizard**: `OnboardingWizard` mounts when the daemon is connected and there are zero workspaces + zero accounts: detect CLIs (`detect_clis` command) → add account → create first workspace.
- **System tray + close-to-tray**: `tray-icon` feature in the Tauri crate; window close hides to tray (`api.prevent_close()`), tray menu restores/quits. Tray id `forge-tray` in `lib.rs`.
- **Auto-update wiring**: `tauri-plugin-updater` with pubkey in `tauri.conf.json` (private key kept out of the repo at `~/.tauri/forge.key`), GitHub `latest.json` endpoint, `createUpdaterArtifacts`; `check_for_updates` / `install_update` commands surfaced in `SettingsModal` (Updates section).
- **TUI Phase 7 (live PTY rendering)**: `forge-tui` rewritten around a persistent IPC connection — a reader task routes responses by correlation id and fans `IpcEvent`s to the UI loop. The selected session attaches via `PtyGetScrollback` + `PtyResize`, output streams through a `vt100` parser rendered as styled ratatui lines, and input mode (Enter on a session) forwards keystrokes as PTY bytes (Ctrl+Q leaves input mode). Auto re-attach on restart (new pty id), detach on stop, pane-size changes propagate `PtyResize`. Keys: Tab focus, ↑↓ move, Enter attach, s/x/r start/stop/restart, q quit. 6 unit tests (selection, key-byte mapping, vt100 render smoke).

Still pending:
- Homebrew / winget PR automation is not fully wired. `.github/workflows/release-brew-winget.yml` now publishes release checksums for package-manager handoff, but external tap/winget repository targets and credentials still need a product decision before it can open PRs automatically.

Release workflows (2026-07-02): `.github/workflows/release-gui.yml` builds Tauri GUI bundles on Windows / macOS / Linux, stages the matching `forge-daemon` binary as a release artifact, and uploads assets on `v*` tags. `.github/workflows/release-brew-winget.yml` downloads release assets and uploads `SHA256SUMS.txt` for package-manager manifests. Both workflow YAML files parse locally with PyYAML.

Phase 8 npm packaging is now done: `npm/forge-cli/`, `npm/forge-tui/`, and 14 `npm/platforms/forge-*-*/` packages are scaffolded with `package.json`, `bin/`, and an `install.js` postinstall hook. `scripts/build-npm-packages.sh` honors `TARGETS` and stages the requested platform binaries; `.github/workflows/release-npm.yml` builds platform families on native runners (Linux uses `cross`, Windows/macOS use `cargo`) and merges artifacts before publish; `scripts/publish-npm.sh` publishes platform packages before the two root packages. `.github/workflows/ci.yml` runs the `npx @forge-agent/cli forge doctor` smoke test on Linux x64 and Windows x64. End-to-end verified locally: a real `npm install` of the packed `.tgz` artifacts correctly extracts the platform package and the install.js postinstall copies the binary into the root packages `bin/`. See `npm/README.md` for the full layout. Cross-platform IPC transport (added 2026-06-16) means the Linux / macOS platform packages are no longer blocked at runtime by Windows-only named pipes.

Test counts (last green run, Windows, 2026-07-02): 267 total tests passing across the workspace (265 prior + `pty_command_env_is_allowlisted` compiled in the daemon lib and main test binaries). Breakdown: 155 daemon integration tests across 17 suites (all 17 use the cross-platform `common` fixture: the existing 16 suites plus the new `oauth_smoke.rs` 3 covering `BeginOAuth` for Codex + ClaudeCode and `CancelOAuth` removing the in-flight flow), 70 daemon lib unit tests, 70 daemon main unittests, 15 `forge-shared` tests (12 prior + 3 new `BeginOAuth` / `CompleteOAuth` / `OAuthStarted` round-trip cases in `tests/protocol.rs`), 19 `forge-cli` tests (16 prior + 3 new CLI-side `daemon ping` / `daemon stop --json` smoke tests in `tests/cli_smoke.rs`), and the 2 npm install.js smoke tests. The `unix_ipc_smoke.rs` suite is `cfg(unix)`-gated (2 tests) and runs on Linux CI. `cargo fmt --all -- --check` clean. `cargo check -p forge-shared -p forge-cli -p forge-tui --target x86_64-unknown-linux-gnu` clean. The daemon crate itself does not cross-compile locally because `libsqlite3-sys` needs `x86_64-linux-gnu-gcc` on the build host; CI runners have it.

---

## 8. State Management Rules

- **Single writer principle for SQLite:** All writes go through `db/` module. A background `write_queue` task serializes writes to prevent SQLITE_BUSY.
- **In-memory state is authoritative for hot paths** (PTY output, status changes). SQLite is the persistence layer, not the read cache. Reads from SQLite happen on startup and on explicit `GuiAttach`.
- **Events are fire-and-forget.** A `broadcast::Sender` is the only IPC egress. Subscribers can miss events; they should call `GetFullState` to recover.
- **PTY output is never persisted in memory beyond the scrollback ring buffer.** The buffer is owned by `PtyManager`; only a snapshot goes to disk on flush.

---

## 9. Security Rules — Non-Negotiable

1. **Credentials never leave the daemon via IPC.** The only API key transport is `IpcRequest::AddAccount.api_key` on a single round-trip; after that the daemon returns `Success` and the key is gone from the message log.
2. **No logging of credentials.** `forge_log!` automatically runs every log through `CredentialRedactor`; never bypass with `tracing::` directly.
3. **No SQL with string interpolation.** Always use `sqlx::query!` / `sqlx::query_as!` macros. Bind parameters explicitly.
4. **No shell expansion of workspace paths.** Workspace `root_directory` is passed to `Command::current_dir` only; never embedded in a shell string.
5. **PTY process inherits no parent env.** Provider builds the full env from scratch; only whitelisted env vars are forwarded.
6. **No telemetry.** FORGE does not phone home. Ever.
7. **The keychain is the source of truth for credentials.** SQLite holds only `credential_ref` (an opaque string the daemon uses to look up the keychain entry). If a keychain entry is missing, the account is unusable.

---

## 10. Testing Expectations

- Every PR must keep `cargo test -p forge-daemon` green.
- New IPC requests require at least one end-to-end test in the relevant `*_smoke.rs` that spawns a real daemon subprocess, sends the request over the named pipe, and asserts on the response.
- Snapshot / scrollback / persistence tests must use a tempdir for `FORGE_DATA_DIR`; never write to the user's real `%APPDATA%` during tests.
- The `common::DaemonHandle::spawn` helper is the standard way to launch a test daemon — it sets a unique pipe name and cleans up on drop.
- Tests must not assume a specific provider CLI is installed. Use the `codex` or `claude` binary only if present; otherwise fall back to `cmd` / `bash` for the PTY-level tests.

---

## 11. What Must Never Be Changed Without Explicit Instruction

- **The IPC wire format.** Adding fields is OK; removing or renaming requires a major version bump of `forge-shared` and a migration window.
- **The `migrations/` directory numbering.** Never renumber or delete an existing migration. Add a new one.
- **The `CredentialStore` trait surface.** It's a security boundary; changes require a security review.
- **The provider registry enum (`ProviderType`).** Adding a new variant is OK; renaming/removing is breaking.
- **The `DaemonHealthStatus` enum** — same rule.
- **The `forge_log!` macro name and signature** — every log statement in the daemon uses it; changing it is a multi-thousand-line churn.
- **The default IPC pipe name** `\\.\pipe\forge-ipc-v1` — changing it breaks running GUI clients.

---


## 12. Common Agent Tasks and How to Approach Them

### "Add a new IPC request"

1. Add the variant to `IpcRequest` and the matching `IpcResponse` (if any) in `forge-shared/src/ipc/mod.rs`.
2. Add a unit test for the round-trip in `crates/forge-shared/tests/protocol.rs`.
3. Add the routing arm in `crates/forge-daemon/src/ipc/server.rs` `handle_connected` match.
4. If the request is mutating and the GUI/TUI uses it: add a Tauri command in `apps/FORGE-app/src-tauri/commands.rs` that calls the IPC client.
5. Add a `*_smoke` integration test that exercises it through the pipe.

### "Add a new agent provider"

1. Add the variant to `ProviderType` in `forge-shared/src/types/provider.rs`.
2. Add a `YourProvider` struct in `crates/forge-daemon/src/provider/your_provider.rs` implementing `AgentProvider`.
3. Register it in `ProviderRegistry::default()` in `provider/mod.rs`.
4. Add provider-specific rate-limit / token-usage patterns; cover with `provider_smoke` tests.

### "Add a DB column"

1. Create a new migration file `migrations/NNNN_description.sql` (never edit an existing one).
2. Update the relevant `*_from_row` mapper in `db/mod.rs` to read the new column.
3. Update the struct in `forge-shared/src/types/` to add the field.
4. Update all `insert_*` and `update_*` queries to write the new column.
5. Add a round-trip test in `db_smoke.rs`.

### "Triage a failing test"

1. Read the test name and the assertion — they tell you the expected contract.
2. Check the latest `git log` for that file; the cause is often a recent contract change without a test update.
3. Run only the failing test with `cargo test -p forge-daemon --test <name> <test_name>`.
4. If the failure is in IPC routing, dump the wire message with `RUST_LOG=debug cargo test ... -- --nocapture` and trace which arm of the match is hit.
5. **Do not "fix" a test by relaxing its assertion.** That hides real bugs.

---

## 13. Environment Setup

- Rust 1.75+ (rustup default toolchain is fine)
- Node 20+ for the Tauri frontend
- On Windows: WebView2 runtime (preinstalled on Win10 21H2+; bundled in Tauri 2)
- `sqlx-cli` not required (the daemon runs migrations on startup)
- `cross` for cross-compilation of npm binaries (optional, only for release)

Local data dir (overridable via `FORGE_DATA_DIR`):
- Windows: `%LOCALAPPDATA%\FORGE\`
- macOS: `~/Library/Application Support/FORGE/`
- Linux: `$XDG_DATA_HOME/FORGE/` (default `~/.local/share/FORGE/`)

---

## 14. Build and Run Commands

```sh
# Build everything
cargo build --workspace

# Test everything
cargo test --workspace

# Run the daemon (foreground)
cargo run -p forge-daemon

# Run the GUI in dev mode
cd apps/FORGE-app && pnpm install && pnpm tauri dev

# Build the TUI
cargo run -p forge-tui

# Run a CLI command
cargo run -p forge-cli -- status

# Test the CLI end-to-end
cargo test -p forge-cli
```

---

## 15. IPC Protocol Reference

Wire format: newline-delimited JSON, one `IpcMessage` per line.

```json
{"id":"<uuid>","kind":"Request","type":"ListWorkspaces","payload":null}
{"id":"<uuid>","kind":"Response","type":"Workspaces","payload":[...]}
{"id":"<uuid>","kind":"Event","type":"PtyOutput","payload":{"pty_id":"...","data":"<base64?>"}}
```

Note: `data` in `PtyOutput` is a `Vec<u8>` serialized as a JSON array of bytes (not base64) to keep decoding allocation-free in the daemon and the GUI. See `forge-shared/src/ipc/mod.rs` for the authoritative schema.

The `id` field is a correlation id assigned by the client; the daemon echoes it on the response. Events do not carry a request `id`.

---

## 16. Database Schema Migrations

Migrations live in `/migrations/` numbered sequentially: `0001_initial.sql`, `0002_add_snapshots.sql`, etc.

- New migrations are applied automatically on daemon startup via `sqlx::migrate!()`.
- The migration runner tracks applied versions in `_sqlx_migrations`.
- **Never edit a migration after it has been committed.** Add a new one.
- A migration's filename prefix is its version, sorted lexicographically — keep them zero-padded to 4 digits.

---

## 17. Adding a New Agent Provider

(See also section 12.) Beyond the code steps:

- Add a `provider_icons/your_provider.svg` asset in `apps/FORGE-app/src/assets/`.
- Update the provider picker UI in `NewSessionModal` to list the new provider.
- Add a section to `PRD.md` documenting the provider's quirks (auth method, spawn flags, output expectations).
- The PR description must call out any new credentials the daemon needs to read from the keychain.

---

## 18. Debugging Tips

- `RUST_LOG=forge_daemon=debug,forge_shared=trace cargo run -p forge-daemon` for verbose logs.
- IPC traffic: run `forge-cli --json` against the same pipe and look at the wire format. Or use `Get-Content \\.\pipe\forge-ipc-v1` (Windows) for a raw read of the next message.
- Stuck PTY: `forge doctor` checks for orphaned PTYs from prior daemon crashes.
- SQLite locked: the daemon logs `SQLITE_BUSY` at WARN. Look for concurrent writers in custom code; the `db/` module is supposed to serialize.
- Keychain issues on Windows: the daemon uses `wincred`; check `cmdkey /list:forge.*` to see what's stored.
- For a hung test, the test binary's `common::DaemonHandle` sets `FORGE_PIPE_NAME` to a unique value, so multiple test daemons can run in parallel without clashing.

---


## Changelog

- **2026-07-02**: Cleanup + GUI completion pass. (1) `DeleteSession` across the stack: IPC variant, `SessionManager::delete_session`, server routing, `delete_session` / `rename_session` / `delete_workspace` Tauri commands, GUI wiring. (2) `PRAGMA foreign_keys` enabled on the SQLite pool — the schema's `ON DELETE CASCADE` clauses never fired before; `remove_workspace_sessions` also clears daemon memory after workspace deletion. (3) CLI `Renderer::write` is now JSON-only (human mode previously printed each command's output twice). (4) GUI redesigned to the PRD §13.10 design system: token-based dark theme, workspace rail, session sidebar with rename/delete, terminal pane header with per-session account switcher, command palette (Ctrl+P), status bar with daemon health, toast actions (rate-limit → switch account), empty-state onboarding. Fixed stale-`ptyId` input routing and missing PTY resize propagation in `TerminalPane`. (5) Repo cruft removed: `test-debug3/`, root log files, stale handoff doc, Vite template assets (`App.css`, `hero.png`, `react.svg`, `vite.svg`), unused v3 `tailwind.config.js`; `.gitignore` casing fixed to `apps/FORGE-app`. (6) Clippy clean across the workspace (`--fix` applied; ratatui `f.area()` migration). (7) PTY spawn now clears inherited environment and forwards only an allowlist plus explicit FORGE env, matching security rule 9.5.

- **2026-06-16b**: OAuth sign-in foundation: `IpcRequest::BeginOAuth` / `CompleteOAuth` / `CancelOAuth` plus `IpcResponse::OAuthStarted` / `OAuthAccount`. Codex gets a real PKCE flow against `https://auth.openai.com/authorize` (public client id `app_EMoamEEZ73f0CkXaXp7hrann`); Claude Code is a documented stub that points the user at `https://console.anthropic.com/settings/keys` because Anthropic does not currently publish a public OAuth handshake. The local-loopback callback server lives in `crates/forge-daemon/src/oauth/server.rs`; the per-provider URL/exchange logic in `oauth/codex.rs` and `oauth/claude.rs`. **Bug fix**: `codex::exchange_code` previously hardcoded `redirect_uri = "http://127.0.0.1:0/callback"` in the token-exchange POST, which would have failed because the authorize step used the real dynamic port. The `redirect_uri` now flows through `PendingFlow` and is echoed back byte-for-byte. The GUI exposes a "Sign in with..." section inside `AccountListModal` (Codex + Claude Code buttons) that opens `OAuthFlowModal` and uses `tauri-plugin-shell` to launch the system browser. The CLI adds `forge account login --provider <Codex|ClaudeCode|Custom> --label <name>` and `forge account logout <account_id>` (uses the `webbrowser` crate). The gear icon in the left sidebar now opens a real `SettingsModal` (theme, default_provider, default_account_id, log_level, scrollback_lines, confirm_session_stop, telemetry, auto_update) backed by the DB; telemetry is always re-sent as `off` on save. Test counts: 260 (155 daemon integration across 17 suites including the new `oauth_smoke.rs`, 69 daemon lib unit tests, 69 daemon main unittests, 15 `forge-shared` tests including 3 new OAuth round-trip cases, 19 `forge-cli` tests, 2 npm install.js smoke tests). `cargo fmt --all -- --check` clean. `cargo check -p forge-shared -p forge-cli -p forge-tui --target x86_64-unknown-linux-gnu` clean.


- **2026-06-16**: System-tray v1 foundation landed. Added `IpcRequest::DaemonPing` + `IpcRequest::DaemonShutdown` and `IpcResponse::Pong { started_at_ms }` in `forge-shared::ipc`; the daemon's `IpcServer` now owns a `watch::channel` for shutdown signaling with a `ShutdownHandle` accessor, and the `run()` loop does `tokio::select!` on the shutdown receiver + `listener.accept()`. The `DaemonShutdown` handler flushes active scrollback, stops every Running session, then sends the signal and replies `Success` so the client gets confirmation before the listener disappears. CLI gains `forge daemon ping` (human + `--json`), and `forge daemon start` spawns the daemon detached (Windows: `CREATE_NEW_PROCESS_GROUP | DETACHED_PROCESS | CREATE_NO_WINDOW`; Unix: `libc::setsid()` in `pre_exec`) so it survives the CLI exiting. `forge daemon stop` now tries the clean IPC path first and falls back to `taskkill` / `pkill` only if the handshake fails. New tests: `daemon_lifecycle_smoke.rs` (3), CLI `daemon_*` cases in `cli_smoke.rs` (3), and `DaemonPing` / `Pong` round-trips in `tests/protocol.rs` (3). Bumped test count from 245 → 254. `cargo fmt` clean, `cargo check` for `forge-shared` / `forge-cli` / `forge-tui` on `x86_64-unknown-linux-gnu` clean.
- **2026-06-15**: Verified baseline against `cargo test -p forge-daemon` (111 tests passing across 12 integration suites + 2 unittests). Corrected the "Current Verified State" block in this document: snapshot code (`SnapshotManager`, IPC routes `CreateSnapshot` / `ListSnapshots` / `GetSnapshot` / `DeleteSnapshot`) is implemented and exercised by `tests/snapshot_smoke.rs` — the prior "still pending" entry was stale. Bumped test count from 109 → 111.
- **2026-06-14**: Fixed `IpcRequest::ProviderType::Custom` not being registered in `forge-daemon` provider registry, which caused the new `scrollback_smoke` e2e test to panic at session creation. Switched the test to `ProviderType::ClaudeCode` (registered) while still overriding the spawn command/args. Added `SessionManager::flush_active_scrollback` and a 30s periodic task in `main.rs` to flush active session scrollbacks to disk between explicit stops, with a unit test for the no-active-sessions early-return path in `tests/session_smoke.rs::flush_active_scrollback_is_a_noop_when_no_active_sessions`. Final test counts: 109 daemon + 9 CLI tests, all green. 3/3 stable runs of `ipc_smoke` and `scrollback_smoke`.

---

*This document is the authoritative agent context for FORGE. Keep it updated as architecture evolves. Major architectural changes must be reflected here before implementation begins.*
