# agents.md — FORGE Implementation Guide for Coding Agents

> **Purpose:** This file is the primary context document for any coding agent (Claude Code, Codex, etc.) working on the FORGE codebase. Read this file completely before making any changes. It defines architecture, module boundaries, implementation phases, conventions, and what must never be touched without explicit instruction.

> **Last Updated:** 2026-06-14  
> **Product PRD:** See `PRD.md`

---

## Current Verified State (as of 2026-06-14)

The following Phase 2-5 items are wired and verified by the test suite:

- **Layout persistence**: `IpcRequest::SaveLayout` / `GetLayout` in `forge-shared`; `WorkspaceManager::save_layout` / `get_layout` persist split sizes to the `layout_configs` table. Frontend (`apps/forge-app/src/App.tsx`) hydrates on first workspace activation and saves from `Group.onLayoutChange` (guarded by a change-detection check to avoid re-save loops).
- **Scrollback persistence (Phase 5)**: `PtyManager::flush_scrollback_to_disk` and `restore_scrollback_from_disk` write / read `{data_dir}/scrollback/{session_id}.bin`. `SessionManager::start_session` restores prior scrollback after PTY spawn; `stop_session` flushes before kill. A 30s periodic flush (`SessionManager::flush_active_scrollback`) runs from `main.rs` so a hard crash does not lose recent output. Covered by `tests/scrollback_smoke.rs` (`scrollback_survives_stop_then_start`).
- **Settings**: `IpcRequest::GetSettings` / `UpdateSettings` are DB-backed via the `settings` table.
- **Daemon recovery**: `SessionManager::load_from_db` downgrades any sessions that were `Running` / `Idle` / `Waiting` at last shutdown to `Stopped`, clearing `pid` and `pty_id`. Covered by `tests/session_smoke.rs::load_from_db_recovers_existing_sessions_as_stopped`.

Still pending (Phase 5+):

- Snapshots: `0002_add_snapshots.sql` defines `workspace_snapshots` and `mcp_servers` tables but no Rust code uses them yet. `crates/forge-daemon/src/snapshot/` does not exist.
- Daemon-as-system-tray: daemon currently runs as a console process started by the GUI on launch; tray icon and detached-process mode are not implemented.
- TUI (`forge-tui`) and full CLI subcommand coverage are pending Phase 7-8.

Test counts (last green run): 109 daemon tests across 12 integration suites, plus 9 CLI tests, all passing.

---

## Table of Contents

1. [What FORGE Is](#1-what-forge-is)
2. [Repository Layout](#2-repository-layout)
3. [Architecture Overview](#3-architecture-overview)
4. [Module Definitions and Boundaries](#4-module-definitions-and-boundaries)
5. [Implementation Phases](#5-implementation-phases)
6. [Key Interfaces and Contracts](#6-key-interfaces-and-contracts)
7. [Coding Conventions](#7-coding-conventions)
8. [State Management Rules](#8-state-management-rules)
9. [Security Rules — Non-Negotiable](#9-security-rules--non-negotiable)
10. [Testing Expectations](#10-testing-expectations)
11. [What Must Never Be Changed Without Explicit Instruction](#11-what-must-never-be-changed-without-explicit-instruction)
12. [Common Agent Tasks and How to Approach Them](#12-common-agent-tasks-and-how-to-approach-them)
13. [Environment Setup](#13-environment-setup)
14. [Build and Run Commands](#14-build-and-run-commands)
15. [IPC Protocol Reference](#15-ipc-protocol-reference)
16. [Database Schema Migrations](#16-database-schema-migrations)
17. [Adding a New Agent Provider](#17-adding-a-new-agent-provider)
18. [Debugging Tips](#18-debugging-tips)

---


## 1. What FORGE Is

FORGE ships as **four executable components** that all share one background daemon and one data layer:

| Component | Crate | Distributed as | Role |
|---|---|---|---|
| **Daemon** | `forge-daemon` | Bundled in GUI installer; `@forge-agent/daemon` npm pkg for TUI-only users | Source of truth. Manages all PTYs, sessions, credentials, IPC server. Runs even when GUI is closed. |
| **GUI** | `forge-app` | Tauri installer (`.exe` / `.dmg` / `.AppImage`) | Visual multi-pane workspace manager. Pure view + command layer over daemon. |
| **TUI** | `forge-tui` | `@forge-agent/tui` npm/bun package | Keyboard-driven terminal interface. Pure view + command layer over daemon. |
| **CLI** | `forge-cli` | `@forge-agent/cli` npm/bun package | Daemon controller for scripting, shell integration, and power users. |

> **The daemon is the source of truth. GUI, TUI, and CLI are all thin clients that send commands and receive events.**

---

## 2. Repository Layout

```
nexus/
├── Cargo.toml                    # Rust workspace root
├── package.json                  # Node.js workspace root (pnpm)
├── pnpm-workspace.yaml           # pnpm workspace: apps/forge-app, npm/*
│
├── crates/
│   ├── forge-daemon/             # Background daemon binary
│   │   ├── src/
│   │   │   ├── main.rs
│   │   │   ├── ipc/              # IPC server (named pipe / unix socket)
│   │   │   ├── pty/              # PTY management
│   │   │   ├── session/          # Session lifecycle
│   │   │   ├── workspace/        # Workspace config management
│   │   │   ├── account/          # Credential management
│   │   │   ├── provider/         # Agent provider adapters
│   │   │   ├── db/               # SQLite via sqlx
│   │   │   ├── log/              # Structured logging + redaction
│   │   │   └── monitor/          # Resource usage polling
│   │   └── Cargo.toml
│   │
│   ├── forge-tui/                # Ratatui TUI binary
│   │   ├── src/
│   │   │   ├── main.rs
│   │   │   ├── app.rs            # TUI app loop
│   │   │   ├── views/            # TUI view components
│   │   │   ├── input.rs          # Keyboard event handling
│   │   │   └── ipc_client.rs     # IPC client (reuses forge-shared)
│   │   └── Cargo.toml
│   │
│   ├── forge-cli/                # Lightweight CLI binary (forge status, forge sessions, etc.)
│   │   ├── src/
│   │   │   ├── main.rs
│   │   │   ├── commands/         # One file per subcommand
│   │   │   │   ├── status.rs
│   │   │   │   ├── sessions.rs
│   │   │   │   ├── start.rs
│   │   │   │   ├── stop.rs
│   │   │   │   ├── switch_account.rs
│   │   │   │   ├── doctor.rs     # Setup diagnostics
│   │   │   │   ├── logs.rs
│   │   │   │   ├── snapshot.rs
│   │   │   │   ├── init.rs       # Scaffold forge.workspace.json
│   │   │   │   └── completions.rs
│   │   │   ├── output.rs         # Human-readable + --json output formatting
│   │   │   └── ipc_client.rs     # IPC client (reuses forge-shared)
│   │   └── Cargo.toml
│   │
│   └── forge-shared/             # Shared types and IPC protocol definitions
│       ├── src/
│       │   ├── lib.rs
│       │   ├── types/            # WorkspaceConfig, SessionConfig, Account, etc.
│       │   ├── ipc/              # IpcMessage, IpcRequest, IpcResponse enums
│       │   └── error.rs          # Shared error types
│       └── Cargo.toml
│
├── apps/
│   └── forge-app/                # Tauri GUI application
│       ├── src-tauri/            # Tauri backend (Rust)
│       │   ├── src/
│       │   │   ├── main.rs
│       │   │   ├── commands.rs   # Tauri command handlers (thin wrappers over IPC)
│       │   │   └── ipc_client.rs # Uses forge-shared IPC client
│       │   └── Cargo.toml
│       └── src/                  # React frontend
│           ├── main.tsx
│           ├── App.tsx
│           ├── store/            # Zustand stores
│           ├── components/       # UI components
│           │   ├── workspace/
│           │   ├── session/
│           │   ├── terminal/     # xterm.js wrapper
│           │   ├── account/
│           │   └── palette/      # Command palette
│           ├── hooks/            # Custom React hooks
│           ├── lib/              # Utilities, API client to Tauri commands
│           └── types/            # TypeScript types (mirrored from forge-shared)
│
├── npm/                          # npm package scaffolding for TUI + CLI distribution
│   ├── forge-tui/                # Root package: @forge-agent/tui
│   │   ├── package.json          # optionalDependencies → platform packages
│   │   ├── install.js            # Detects platform+arch, copies correct binary
│   │   └── bin/                  # Populated by install.js at install time
│   ├── forge-cli/                # Root package: @forge-agent/cli
│   │   ├── package.json
│   │   ├── install.js
│   │   └── bin/
│   └── platforms/                # Platform-specific binary wrapper packages
│       ├── forge-tui-win32-x64/
│       ├── forge-tui-win32-arm64/
│       ├── forge-tui-darwin-x64/
│       ├── forge-tui-darwin-arm64/
│       ├── forge-tui-linux-x64-gnu/
│       ├── forge-tui-linux-x64-musl/
│       ├── forge-cli-win32-x64/
│       ├── forge-cli-darwin-arm64/
│       └── ...                   # Same platform matrix for CLI
│
├── scripts/
│   ├── build-npm-packages.sh     # Copies built Rust binaries into npm/platforms/*/
│   ├── publish-npm.sh            # Publishes platform packages first, then root packages
│   └── release.sh                # Orchestrates: build → sign → publish → winget/brew PRs
│
├── .github/
│   └── workflows/
│       ├── ci.yml                # Run tests on all PRs
│       ├── release-gui.yml       # Build + sign + publish Tauri GUI installer
│       ├── release-npm.yml       # cross-rs matrix build → publish npm packages
│       └── release-brew-winget.yml # Auto-submit Homebrew + winget PRs on new release
│
├── migrations/                   # SQLite migration files (numbered, sequential)
│   ├── 0001_initial.sql
│   ├── 0002_add_snapshots.sql
│   └── ...
│
├── templates/                    # Built-in workspace templates
│   └── default.json
│
├── docs/
│   ├── PRD.md                    # Product requirements
│   ├── agents.md                 # This file
│   └── ARCHITECTURE.md           # Deep-dive architecture notes
│
└── tests/
    ├── daemon/                   # Integration tests for daemon
    ├── ipc/                      # IPC protocol conformance tests
    ├── cli/                      # CLI subcommand integration tests
    └── e2e/                      # End-to-end tests (WebDriver + Tauri test harness)
```

---


## 3. Architecture Overview

### Data Flow (GUI → Daemon → PTY)

```
User types in xterm.js
       ↓
React keydown event → invoke Tauri command "pty_write"
       ↓
Tauri command handler → sends IpcRequest::PtyWrite { pty_id, data } over named pipe
       ↓
Daemon IPC server receives request → routes to PtyManager
       ↓
PtyManager writes data bytes to PTY master fd
       ↓
PTY process (claude / codex) receives input
```

### Data Flow (PTY → Daemon → GUI)

```
PTY process writes output bytes
       ↓
PtyManager reads from PTY master fd (async loop per PTY)
       ↓
OutputProcessor: checks for rate-limit patterns, token usage patterns
       ↓
Daemon broadcasts IpcEvent::PtyOutput { pty_id, data } to all connected clients
       ↓
Tauri IPC client receives event → Tauri emits JS event "pty-output"
       ↓
React listens to "pty-output" → xterm.js.write(data)
```

### Session Persistence Flow (App Close → Reopen)

```
User closes GUI window
       ↓
Tauri sends IpcRequest::GuiDetach to daemon
       ↓
Daemon marks this GUI client as disconnected; all PTYs continue running
       ↓
---- time passes ----
User opens GUI again
       ↓
Tauri starts → opens named pipe connection to daemon
       ↓
Tauri sends IpcRequest::GuiAttach
       ↓
Daemon responds with IpcResponse::FullState { workspaces, sessions, session_states }
       ↓
React populates Zustand store from full state
       ↓
For each session pane: send IpcRequest::PtyGetScrollback { pty_id }
       ↓
xterm.js writes scrollback, then streams live output from daemon
```

---


## 4. Module Definitions and Boundaries

### 4.1 `forge-daemon` Modules

#### `pty/`

**Responsibility:** Spawn, resize, kill, read, and write to PTY processes. Abstract over OS differences (ConPTY on Windows, POSIX openpty on macOS/Linux).

**Key types:**
- `PtyHandle` — opaque handle to a running PTY
- `PtyManager` — owns all live `PtyHandle`s; indexed by `PtyId (UUID)`
- `PtyOutput` — streamed output bytes from a PTY

**Rules:**
- This module has NO knowledge of sessions, workspaces, or accounts
- It only knows about PTY processes and their I/O
- All spawning goes through `PtyManager::spawn(command, args, env, cwd, size)`
- On Windows: use `portable_pty::native_pty_system()` which returns ConPTY
- PTY output must flow through `OutputProcessor` before being forwarded

#### `session/`

**Responsibility:** Manage session lifecycle (create, start, stop, restart, status tracking). Coordinate between PTY manager and database.

**Key types:**
- `SessionManager` — owns session state; handles lifecycle transitions
- `SessionHandle` — tracks a live session (config + state + PTY ID)
- `SessionStatus` — enum: Running, Idle, Waiting, RateLimited, Stopped, Error, Suspended

**Rules:**
- Session state must be written to SQLite on every status transition
- Session manager calls `PtyManager` to spawn/kill PTYs, but never holds PTY handles directly
- When a session is `RateLimited`, do NOT automatically restart — emit `SessionEvent::RateLimitDetected` and wait for explicit `SessionManager::switch_account(session_id, new_account_id)`

#### `workspace/`

**Responsibility:** Load, save, and manage workspace configurations. Handle workspace lifecycle (create, archive, delete, snapshot).

**Key types:**
- `WorkspaceManager`
- `WorkspaceConfig`

**Rules:**
- Always write to SQLite via `db/` module; never write workspace JSON files directly
- Backup workspace config before every write (copy to `_prev` column in SQLite)
- Workspace deletion must check for active sessions and refuse if any are `Running` without explicit `force=true`

#### `account/`

**Responsibility:** Store, retrieve, and manage agent provider credentials. Interface with OS keychain.

**Key types:**
- `AccountManager`
- `Account`
- `CredentialStore` trait with platform-specific implementations

**Rules:**
- Credentials must ONLY flow out of this module as `CredentialInjection { key: String, value: String }` for the specific purpose of PTY env injection at spawn
- Credentials must NEVER be logged, serialized to JSON, or put in any IPC message
- The `CredentialInjection` struct must not implement `Debug` or `Display`
- Account metadata (label, provider, last used) is stored in SQLite; the key itself is ONLY in the OS keychain

#### `provider/`

**Responsibility:** Per-agent-CLI knowledge: what command to run, what env vars to inject, what output patterns mean rate limiting, how to parse token usage.

**Key types:**
- `AgentProvider` trait
- `ClaudeCodeProvider`
- `CodexProvider`

**Rules:**
- Adding a new provider should require ONLY adding a new file in `provider/` implementing `AgentProvider`
- No provider-specific code should appear in `session/`, `pty/`, or `workspace/`
- Provider detection (is the CLI installed?) must be side-effect free; it only reads PATH

#### `db/`

**Responsibility:** All SQLite interactions. Schema migrations. Query functions.

**Rules:**
- All SQL must be in this module; no raw SQL anywhere else
- Use `sqlx::query!` or `sqlx::query_as!` macros for compile-time query checking
- Migrations are numbered files in `migrations/`; run on startup via `sqlx::migrate!()`
- Sensitive columns (env overrides) must use the `EncryptedText` custom type which transparently encrypts/decrypts
- Never expose raw `sqlx::Row`; always map to domain types before returning

#### `log/`

**Responsibility:** Structured logging with automatic credential redaction.

**Rules:**
- ALL log statements in the entire daemon must use the `forge_log!` macro from this module, not `tracing::` directly
- The macro passes output through `CredentialRedactor` before emitting
- `CredentialRedactor` maintains a regex set of known key patterns (e.g., `sk-ant-...`, `sk-...`) and replaces them with `[REDACTED]`
- Log level is controlled by `FORGE_LOG` env var

#### `ipc/`

**Responsibility:** Named pipe server (Windows) / Unix socket server (macOS/Linux). Accept client connections, route requests, broadcast events.

**Rules:**
- IPC message types are defined in `forge-shared/src/ipc/`; never define message types here
- This module only does: serialize/deserialize messages, route requests to correct manager, broadcast events to all connected clients
- Use `serde_json` for message encoding (newline-delimited JSON, one message per line)

---

### 4.2 `forge-shared` Module

This crate is the **contract layer** between daemon, GUI, TUI, and CLI.

**Rules:**
- Any type that crosses a process boundary (IPC, Tauri commands) MUST be defined here
- Types must derive `serde::Serialize`, `serde::Deserialize`, and `Clone`
- Breaking changes to types in this crate are considered breaking API changes and require a version bump
- No platform-specific code in this crate

---

### 4.3 `forge-cli` Module

**Responsibility:** Expose daemon functionality as a command-line tool. Thin IPC client only — zero business logic.

**Key types:**
- `Cli` — top-level `clap` struct with subcommand enum
- `OutputRenderer` — trait with `HumanRenderer` and `JsonRenderer` implementations
- `DoctorCheck` — result of a single diagnostic check (name, status, message)

**Rules:**
- Every subcommand opens an IPC connection, sends exactly one `IpcRequest`, waits for `IpcResponse`, renders, disconnects
- If no daemon is running (IPC connection refused): print `"forge daemon is not running."` to stderr; exit 1. Do NOT start the daemon automatically.
- `--json` output goes to stdout only. All warnings, prompts, and progress messages go to stderr.
- `doctor` must not require a daemon connection for its first checks (PATH, keychain). Daemon connectivity is one of its checks, not a prerequisite.
- `init` writes `forge.workspace.json` to the current directory. It must warn if a file already exists and prompt before overwriting.
- Shell completions are generated at CLI build time via `clap_complete`; the `completions` subcommand emits them to stdout for the user to redirect.
- The CLI binary must start and print `--help` in < 100ms with no daemon running (no blocking IPC call at startup).

---

### 4.4 `forge-app` Frontend Rules

- All state lives in Zustand stores; no local component state for domain data
- Components are pure UI; they call Tauri commands and read from stores
- No direct calls to the daemon from the frontend; everything goes through Tauri commands
- xterm.js instance is stored in a React `ref`, not in Zustand (it's not serializable)
- Terminal panes use `React.memo` to prevent re-renders from unrelated state changes
- All Tauri command calls are wrapped in typed functions in `src/lib/tauri.ts`

---


## 5. Implementation Phases

Work through phases in order. Do not start a later phase until the earlier phase's acceptance criteria are met.

### Phase 1 — Daemon Core (Foundation)

**Goal:** A working daemon that can spawn PTY sessions and serve them over IPC.

**Tasks (in order):**
1. Set up Cargo workspace with `forge-daemon`, `forge-shared`, `forge-tui` (stub), `forge-cli` (stub), `forge-app` (stub)
2. Implement `forge-shared`: core types (`WorkspaceConfig`, `SessionConfig`, `Account`, `PtyId`)
3. Implement `forge-shared`: IPC message types (`IpcRequest`, `IpcResponse`, `IpcEvent` enums)
4. Implement `db/`: SQLite init, migrations 0001 (initial schema), `EncryptedText` type
5. Implement `pty/`: `PtyManager` with `spawn`, `write`, `kill`, `resize`; output streaming via `tokio::sync::broadcast`
6. Implement `account/`: `CredentialStore` trait + `WindowsCredentialStore` impl
7. Implement `provider/`: `AgentProvider` trait + `ClaudeCodeProvider` + `CodexProvider`
8. Implement `session/`: `SessionManager` with `create`, `start`, `stop`, `restart`, status tracking
9. Implement `workspace/`: `WorkspaceManager` with `create`, `load`, `save`, `list`
10. Implement `ipc/`: named pipe server (Windows); basic request/response + event broadcast
11. Write integration tests: spawn a real bash/sh process via PTY, write to it, read output

**Exit criteria:**
- `cargo test` passes for daemon
- Can start daemon, connect via IPC test client, create workspace, create session, see PTY output in test client

---

### Phase 2 — Tauri Shell + Basic GUI

**Goal:** A window showing one terminal pane connected to a live PTY.

**Tasks (in order):**
1. Set up Tauri v2 project with React + Vite + TypeScript
2. Implement IPC client in `forge-app/src-tauri/` using `forge-shared` types
3. Implement Tauri commands: `create_workspace`, `list_workspaces`, `create_session`, `start_session`, `stop_session`, `pty_write`, `pty_get_scrollback`
4. Implement Tauri event forwarding: daemon `IpcEvent::PtyOutput` → Tauri JS event `pty-output`
5. React: set up Zustand stores (`workspaceStore`, `sessionStore`, `ptyStore`)
6. React: implement `TerminalPane` component wrapping xterm.js
7. React: implement basic workspace list sidebar
8. React: implement session pane container (single pane first)
9. React: connect `TerminalPane` to `pty-output` events and `pty_write` command
10. Implement daemon start-on-app-launch (Tauri plugin or sidecar)

**Exit criteria:**
- App launches, shows workspace list
- User can create a workspace and start a Claude Code session
- Terminal pane shows PTY output and accepts keyboard input

---

### Phase 3 — Split Layout + Multi-Session

**Goal:** Support multiple sessions in a workspace with a split-pane layout.

**Tasks (in order):**
1. Implement split-pane layout engine in React (horizontal + vertical splits, resizable)
2. Implement session list sidebar (sessions in current workspace)
3. Implement "New Session" flow (provider picker + account picker + working dir)
4. Implement pane focus management (click to focus, keyboard tab between panes)
5. Implement session status badges in pane headers (color-coded by status)
6. Implement `stop`, `restart` session actions from pane header
7. Implement layout persistence: save split config to `layout_configs` table on every change
8. Implement layout restore on workspace open

**Exit criteria:**
- Can run 2+ sessions in split panes
- Closing and reopening the app restores the layout exactly

---

### Phase 4 — Account Management + Rate Limit Detection

**Goal:** Multiple accounts; rate limit detection; manual account switch.

**Tasks (in order):**
1. Implement Account management UI: add/remove/label accounts
2. Implement `AccountSwitcherPanel` component (show accounts grouped by provider, one-click switch)
3. Implement per-session account indicator in session header
4. Implement `OutputProcessor` in daemon: scan PTY output for rate-limit patterns per provider
5. When rate limit detected: emit `IpcEvent::RateLimitDetected { session_id }`
6. React: listen for rate limit event, show toast notification on affected session pane
7. Implement `switch_account` Tauri command → daemon restarts session PTY with new credentials
8. Test: inject fake rate-limit output into PTY, verify notification appears

**Exit criteria:**
- Can add 2 Anthropic accounts
- Running Claude Code session shows a toast when rate limit pattern detected
- User can switch to second account; session restarts with new key (verified via env in test)

---

### Phase 5 — Daemon Persistence + Session Recovery

**Goal:** Sessions survive GUI close and app restart.

**Tasks (in order):**
1. Implement daemon as Windows system tray process (or minimal background process) that survives GUI close
2. Implement `GuiDetach` / `GuiAttach` IPC messages
3. Implement `FullState` response: daemon serializes all workspaces + sessions + states on GUI attach
4. Implement scrollback buffer persistence: flush scrollback to disk on session pause/stop and every 30 seconds
5. Implement scrollback restore: on GUI attach, load last scrollback from disk for each session, write to xterm.js before connecting live stream
6. Implement startup recovery: on daemon start after crash, sessions that were `Running` are marked `Stopped`; configs preserved

**Exit criteria:**
- Close GUI with 2 active sessions; reopen GUI; both sessions reconnected with scrollback visible
- Kill daemon process (simulate crash); restart daemon; sessions shown as Stopped; can relaunch each with one click

---

### Phase 6 — Settings, Command Palette, Status Bar

**Goal:** Complete the app shell UX.

**Tasks (in order):**
1. Implement Settings panel (General, Accounts, Terminal appearance)
2. Implement Command Palette (Ctrl+P): fuzzy search over workspaces and sessions
3. Implement Status Bar: daemon status indicator, active session count, total active time
4. Implement Keyboard shortcut cheatsheet overlay
5. Implement onboarding wizard (first launch detection, CLI detection, first account, first workspace)

**Exit criteria:**
- Settings changes persist across restarts
- Command palette navigates to any workspace or session by name
- Onboarding wizard completes without error on a fresh install

---

### Phase 7 — TUI Mode

**Goal:** Full TUI mode using Ratatui, connecting to same daemon.

**Tasks (in order):**
1. Set up `forge-tui` binary with Ratatui
2. Implement IPC client (same as GUI; reuse `forge-shared`)
3. Implement workspace tab bar
4. Implement session pane layout (horizontal/vertical splits using Ratatui layout)
5. Implement PTY terminal rendering in Ratatui using a raw terminal cell buffer
6. Implement keyboard input routing to focused PTY
7. Implement TUI command palette
8. Implement account switcher panel
9. Implement all keyboard shortcuts from PRD Section 14.3

**Exit criteria:**
- `cargo run -p forge-tui` launches in terminal
- Full workflow (create workspace, launch session, type commands, switch account) is keyboard-driven
- TUI connects to same daemon as GUI (can run GUI and TUI simultaneously against same daemon)

---

### Phase 8 — CLI (`forge-cli`) + npm Packaging

**Goal:** `@forge-agent/cli` and `@forge-agent/tui` installable via `npx` / `bunx` on all platforms.

**Tasks (in order):**
1. Implement `forge-cli` binary using `clap` crate for subcommand parsing
2. Implement each subcommand in `crates/forge-cli/src/commands/`:
   - `status` → `IpcRequest::GetFullState`, print summary
   - `sessions` → `IpcRequest::ListSessions` across all workspaces, print table
   - `start` / `stop` → `IpcRequest::StartSession` / `StopSession`
   - `switch-account` → `IpcRequest::SwitchAccount`
   - `logs` → tail `%APPDATA%\FORGE\logs\activity.log` filtered by session ID
   - `snapshot create` → `IpcRequest::CreateSnapshot`
   - `completions` → emit shell completion script via `clap_complete` crate
   - `doctor` → check PATH for CLIs, ping daemon IPC, verify keychain access, print status per check
   - `init` → interactive prompt to scaffold `forge.workspace.json` in current directory
3. Implement `output.rs`: two renderers — human-readable table (default) and `--json` mode for scripts
4. Write integration tests in `tests/cli/`: spawn daemon subprocess, run CLI binary, assert stdout
5. Set up `npm/` scaffold:
   - Write `npm/forge-cli/install.js` using `process.platform` + `process.arch` detection
   - Write `npm/forge-tui/install.js` (same pattern)
   - Write `npm/platforms/*/package.json` stubs with binary path and version
6. Write `scripts/build-npm-packages.sh`: invokes `cross-rs` for all 8 targets, copies binaries into `npm/platforms/*/`
7. Write `scripts/publish-npm.sh`: publishes platform packages first, then root packages (ordering matters)
8. Set up GitHub Actions `release-npm.yml`: matrix build → checksum → publish
9. Test `npx @forge-agent/cli forge doctor` in CI on Linux x64 and Windows x64 runners

**Key rules for `forge-cli`:**
- CLI is a thin IPC client — it calls the daemon for everything; no business logic lives here
- If daemon is not running, all commands except `doctor` exit 1 with: `"forge daemon is not running. Start it with: forge daemon start"`
- `--json` flag produces valid JSON on stdout only; human messages go to stderr
- `forge init` supports both interactive mode and flag-driven mode (`--name`, `--root`, `--provider`) for scripting
- Binary size targets: `forge-cli` < 8MB per platform; `forge-tui` < 15MB per platform
- npm packages must have zero runtime npm dependencies (binary only)

**Exit criteria:**
- `cargo run -p forge-cli -- status` prints session table when daemon is running
- `cargo run -p forge-cli -- doctor` exits 0 on a healthy machine, exits 1 with error list on broken setup
- `cargo run -p forge-cli -- sessions --json | jq .` produces valid JSON
- `npm pack` succeeds on `npm/forge-cli/` and `npm/forge-tui/`
- In CI: `npx @forge-agent/cli forge --version` prints the correct version on Linux x64

---


## 6. Key Interfaces and Contracts

### 6.1 `AgentProvider` Trait

```rust
// In: crates/forge-shared/src/provider.rs

pub trait AgentProvider: Send + Sync {
    /// Human-readable provider name
    fn name(&self) -> &str;

    /// Provider type enum
    fn provider_type(&self) -> ProviderType;

    /// Check if CLI is available on system PATH. No side effects.
    fn detect_installed(&self) -> Option<std::path::PathBuf>;

    /// Build the OS Command for spawning the agent session.
    /// This is the only place credentials are injected into env.
    fn build_spawn_command(
        &self,
        session: &SessionConfig,
        credential: Option<&CredentialInjection>,
    ) -> std::process::Command;

    /// Patterns to match in PTY output indicating rate limit.
    fn rate_limit_patterns(&self) -> &[&str];

    /// Patterns to extract token usage from PTY output.
    fn token_usage_patterns(&self) -> &[TokenUsagePattern];
}
```

### 6.2 `IpcRequest` Enum (abridged)

```rust
// In: crates/forge-shared/src/ipc/mod.rs

#[derive(Serialize, Deserialize, Clone)]
#[serde(tag = "type", content = "payload")]
pub enum IpcRequest {
    GuiAttach,
    GuiDetach,
    ListWorkspaces,
    CreateWorkspace(CreateWorkspacePayload),
    DeleteWorkspace { workspace_id: Uuid, force: bool },
    GetWorkspace { workspace_id: Uuid },
    ListSessions { workspace_id: Uuid },
    CreateSession(CreateSessionPayload),
    StartSession { session_id: Uuid },
    StopSession { session_id: Uuid },
    RestartSession { session_id: Uuid },
    SwitchAccount { session_id: Uuid, account_id: Uuid },
    PtyWrite { pty_id: String, data: Vec<u8> },
    PtyResize { pty_id: String, cols: u16, rows: u16 },
    PtyGetScrollback { pty_id: String },
    ListAccounts,
    AddAccount(AddAccountPayload),
    DeleteAccount { account_id: Uuid },
    GetSessionState { session_id: Uuid },
    GetFullState,
    // ... etc
}
```

### 6.3 `IpcEvent` Enum (broadcast, daemon → all clients)

```rust
#[derive(Serialize, Deserialize, Clone)]
#[serde(tag = "type", content = "payload")]
pub enum IpcEvent {
    PtyOutput { pty_id: String, data: Vec<u8> },
    SessionStatusChanged { session_id: Uuid, status: SessionStatus },
    RateLimitDetected { session_id: Uuid, matched_pattern: String },
    SessionStopped { session_id: Uuid, exit_code: Option<i32> },
    WorkspaceUpdated { workspace_id: Uuid },
    DaemonHealth { status: DaemonHealthStatus },
}
```

### 6.4 `CredentialStore` Trait

```rust
// In: crates/forge-daemon/src/account/credential_store.rs

pub trait CredentialStore: Send + Sync {
    fn set(&self, service: &str, account: &str, secret: &str) -> Result<()>;
    fn get(&self, service: &str, account: &str) -> Result<Option<String>>;
    fn delete(&self, service: &str, account: &str) -> Result<()>;
}
```

The `service` name for FORGE entries in the OS keychain must be: `"forge.account.{provider_slug}"` (e.g. `"forge.account.claude_code"`). The key is stored as the secret, the account label as the OS account name.

## 7. Coding Conventions

- **Naming:** PascalCase for types, snake_case for functions/variables, SCREAMING_SNAKE for consts
- **Error handling:** All fallible functions return `anyhow::Result` (daemon) or `Result<T, ForgeError>` (forge-shared); never `panic!` outside of `unreachable!` for provably-impossible states
- **Async:** Tokio runtime, single-threaded `LocalSet` is forbidden; use `#[tokio::main(flavor = "multi_thread")]`
- **Logging:** Use `forge_log!` macro, never `println!` or `eprintln!` (those bypass redaction). The only `println!` exception is the CLI's own output rendering.
- **Tests:** Every public function in `forge-daemon` should have at least one integration test exercising it through the IPC layer (not direct calls). Unit tests are fine for pure logic.
- **No `unwrap()` in non-test code.** Use `?` with `.context(...)` instead.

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
4. If the request is mutating and the GUI/TUI uses it: add a Tauri command in `apps/forge-app/src-tauri/commands.rs` that calls the IPC client.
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
cd apps/forge-app && pnpm install && pnpm tauri dev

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

- Add a `provider_icons/your_provider.svg` asset in `apps/forge-app/src/assets/`.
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

- **2026-06-15**: Verified baseline against `cargo test -p forge-daemon` (111 tests passing across 12 integration suites + 2 unittests). Corrected the "Current Verified State" block in this document: snapshot code (`SnapshotManager`, IPC routes `CreateSnapshot` / `ListSnapshots` / `GetSnapshot` / `DeleteSnapshot`) is implemented and exercised by `tests/snapshot_smoke.rs` — the prior "still pending" entry was stale. Bumped test count from 109 → 111.
- **2026-06-14**: Fixed `IpcRequest::ProviderType::Custom` not being registered in `forge-daemon` provider registry, which caused the new `scrollback_smoke` e2e test to panic at session creation. Switched the test to `ProviderType::ClaudeCode` (registered) while still overriding the spawn command/args. Added `SessionManager::flush_active_scrollback` and a 30s periodic task in `main.rs` to flush active session scrollbacks to disk between explicit stops, with a unit test for the no-active-sessions early-return path in `tests/session_smoke.rs::flush_active_scrollback_is_a_noop_when_no_active_sessions`. Final test counts: 109 daemon + 9 CLI tests, all green. 3/3 stable runs of `ipc_smoke` and `scrollback_smoke`.

---

*This document is the authoritative agent context for FORGE. Keep it updated as architecture evolves. Major architectural changes must be reflected here before implementation begins.*
