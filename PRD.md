# FORGE — Product Requirements Document

> **Codename:** FORGE  
> **Working Title:** FORGE: Multi-Agent Developer Workspace  
> **Version:** 1.1.0-draft  
> **Status:** Pending Review  
> **Authors:** Product Strategy, Architecture, Engineering  
> **Last Updated:** 2026-06

---

## Table of Contents

1. [Product Summary](#1-product-summary)
2. [Problem Statement](#2-problem-statement)
3. [Goals](#3-goals)
4. [Non-Goals](#4-non-goals)
5. [Target Users / Personas](#5-target-users--personas)
6. [Primary Use Cases](#6-primary-use-cases)
7. [User Journeys](#7-user-journeys)
8. [Functional Requirements](#8-functional-requirements)
9. [Non-Functional Requirements](#9-non-functional-requirements)
10. [Workspace Model](#10-workspace-model)
11. [Session Model](#11-session-model)
12. [Account Management Model](#12-account-management-model)
13. [UI/UX Requirements](#13-uiux-requirements)
14. [Terminal / TUI Requirements](#14-terminal--tui-requirements)
15. [Security Requirements](#15-security-requirements)
16. [Reliability and Recovery Requirements](#16-reliability-and-recovery-requirements)
17. [Performance Requirements](#17-performance-requirements)
18. [Cross-Platform Requirements](#18-cross-platform-requirements)
19. [Data Model Overview](#19-data-model-overview)
20. [Integrations and Extensibility](#20-integrations-and-extensibility)
21. [Analytics / Telemetry / Logging](#21-analytics--telemetry--logging)
22. [Risks and Mitigations](#22-risks-and-mitigations)
23. [Open Questions](#23-open-questions)
24. [Success Metrics](#24-success-metrics)
25. [MVP Scope](#25-mvp-scope)
26. [Future Scope / v2 / v3 Ideas](#26-future-scope--v2--v3-ideas)
27. [Recommended Tech Stack](#27-recommended-tech-stack)
28. [Assumptions](#28-assumptions)
29. [Dependencies](#29-dependencies)
30. [Acceptance Criteria](#30-acceptance-criteria)
31. [Distribution Channels Summary](#distribution-channels-summary)

---

## 1. Product Summary

**FORGE** is a desktop application that serves as a unified control plane for AI coding agent CLI tools. It enables developers to run multiple instances of Claude Code, Codex CLI, and future agent CLIs simultaneously inside isolated, persistent workspaces — without conflicts, credential collisions, or lost terminal state.

FORGE ships in three delivery modes that all share one background daemon:

| Mode | Delivery | Who it's for |
|---|---|---|
| **GUI App** | Tauri installer (`.exe` / `.dmg` / `.AppImage`) | Visual multi-pane workspace manager |
| **TUI** | npm / bun package (`npx @forge-agent/tui`) | Terminal-native keyboard-driven interface |
| **CLI** | npm / bun package (`npx @forge-agent/cli`) | Daemon controller, scripting, CI/CD hooks |

FORGE is best understood as the operating system layer for AI-assisted development workflows. It does not replace Claude Code or Codex — it orchestrates them. It does for AI agents what a window manager does for graphical applications: brings order, persistence, and composability to otherwise chaotic, disconnected tool runs.

**Platform target:** Windows (MVP), macOS and Ubuntu/Linux (v1.1+)

---

## 2. Problem Statement

### 2.1 Core Pain Points

Modern AI coding agents (Claude Code, Codex CLI, Aider, etc.) are powerful but were designed as single-user, single-session, single-terminal tools. When developers scale up usage — multiple projects, multiple agents, multiple accounts — the tooling breaks down:

| Pain Point | User Impact |
|---|---|
| No multi-project isolation | Agent sessions from project A can read/modify files from project B |
| Rate limits on a single account | Work stops entirely; manual account juggling is error-prone |
| Sessions lost on terminal close | Context lost; agent must be reinstructed from scratch |
| No parallel agent execution | One agent runs while others wait; parallelism requires manual terminal gymnastics |
| Credential management is manual | API keys in `.env` files, exposed in shell history, duplicated across projects |
| No session history or replay | No record of what an agent actually did; debugging is hard |
| Split focus across terminal windows | Context switching between 4+ terminal windows causes cognitive overhead |

### 2.2 The Market Gap

No existing tool addresses all of this. `tmux`/`screen` handles multiplexing but has no agent awareness. Cursor and other IDEs are code editors, not agent orchestrators. Docker handles environment isolation but not agent lifecycle management. FORGE occupies a unique, unaddressed position.

### 2.3 The Opportunity

As AI coding agents mature from novelty to daily-driver workflow, developers will run them the way they run tests: many instances, in parallel, against specific scopes of a codebase. FORGE is the harness for that workflow.

---

## 3. Goals

### 3.1 Primary Goals

- **G1** — Allow developers to run multiple agent CLI sessions (Claude Code, Codex, others) simultaneously with zero interference between sessions.
- **G2** — Provide persistent workspaces that survive app restarts, crashes, and reboots.
- **G3** — Enable frictionless account switching when rate limits are hit, without losing work context.
- **G4** — Present a polished GUI and a first-class TUI from a shared backend.
- **G5** — Store credentials securely in OS-native vaults; never in plaintext files.

### 3.2 Secondary Goals

- **G6** — Track API cost and token usage per session and per workspace.
- **G7** — Support workspace snapshots and rollback.
- **G8** — Provide session activity history and terminal replay.
- **G9** — Enable first-party git worktree integration to prevent file conflicts across sessions.
- **G10** — Lay the foundation for a plugin/extension architecture.

### 3.3 Design Philosophy

> Build the operating system for AI coding workflows, not another terminal emulator.

- Agent-awareness is first-class: the app understands what Claude Code and Codex are, not just that they're processes.
- Workspaces are the atomic unit of isolation, not sessions.
- Credentials are never the user's problem to manage per-session.
- State must survive process death.

---

## 4. Non-Goals

| Non-Goal | Rationale |
|---|---|
| Replacing Claude Code or Codex CLI | FORGE wraps them; it is not an agent itself |
| Building a code editor or IDE | Out of scope; use Cursor/VS Code for editing |
| Cloud sync of workspace state (MVP) | V2 feature; too much surface area for MVP |
| Team/multi-user shared workspaces (MVP) | Single-user desktop tool in MVP |
| Web app or remote browser access | Desktop-first; browser delivery is V3+ |
| Building a new LLM or inference runtime | Provider-agnostic; FORGE orchestrates, not infers |
| GUI-based code diffing (MVP) | Basic diff display is acceptable; full diff editor is V2 |
| Automated agent decision making | FORGE does not run agents autonomously without user initiation |

---

## 5. Target Users / Personas

### Persona A — The Power Developer ("The Orchestrator")

**Profile:** Senior engineer at a startup or large company. Runs multiple projects simultaneously. Has multiple API accounts (personal, work, trial). Is comfortable in a terminal but prefers visual organization for multi-task work.

**Goals:**
- Run 4–6 Claude Code sessions against different parts of a monorepo without conflicts.
- Switch to a backup Anthropic account when rate-limited, without losing terminal state.
- See at a glance which agents are active, idle, or waiting.

**Frustrations today:** Juggling 6 terminal tabs, copy-pasting API keys, accidentally having agent sessions read the wrong directory.

---

### Persona B — The Terminal Native ("The Keystroke Minimalist")

**Profile:** Backend or systems developer. Lives in the terminal. Uses `tmux` or `zellij` daily. Would never open a GUI if a TUI exists.

**Goals:**
- Full TUI experience. No mouse required.
- Workspace and session switching via keyboard shortcuts.
- FORGE integrates into their existing terminal workflow.

**Frustrations today:** GUI tools that require mouse clicks, Electron apps that slow down terminals, lack of scriptable interfaces.

---

### Persona C — The AI-First Developer ("The Agent Maximalist")

**Profile:** Indie developer or solo founder building several projects in parallel. Relies heavily on AI agents as pair programmers. Has multiple OpenAI and Anthropic accounts on free/paid tiers.

**Goals:**
- Run Codex for one project, Claude Code for another, simultaneously.
- Switch accounts seamlessly when rate limits hit.
- Keep each project isolated: different git repos, different env vars.

**Frustrations today:** Rate limits kill productivity. Re-setting up agent context after terminal close wastes 10–15 min per session.

---

### Persona D — The Researcher / Experimentalist

**Profile:** ML researcher or AI engineer evaluating and comparing agent outputs. Wants to run the same prompt/task on multiple agents and compare results.

**Goals:**
- Launch identical tasks on Claude Code and Codex simultaneously.
- Compare outputs, file changes, and decisions side by side.
- Replay sessions to understand agent decision paths.

**Frustrations today:** No tooling exists to run comparative agent experiments in a structured, reproducible way.

---

## 6. Primary Use Cases

| ID | Use Case | Persona |
|---|---|---|
| UC-01 | Create a workspace for a project, launch 2 Claude Code sessions targeting different directories | A, C |
| UC-02 | Hit Anthropic rate limit, one-click switch current session to backup account | A, C |
| UC-03 | Close the app, reopen, all sessions and layouts fully restored | A, B, C |
| UC-04 | Run Codex session alongside Claude Code session in the same workspace | C, D |
| UC-05 | Create a workspace snapshot before a risky agent operation; rollback if needed | A, C |
| UC-06 | Switch between 4 workspaces using a TUI keyboard shortcut | B |
| UC-07 | View cost/token usage for all active sessions in the current workspace | A, C |
| UC-08 | Clone a session with the same agent, account, and directory config but fresh terminal state | A, D |
| UC-09 | Search across all workspace logs to find when a specific file was last modified by an agent | A, D |
| UC-10 | Launch a new workspace from a workspace template (preconfigured env vars, agent types, dir layout) | A, C |

---

## 7. User Journeys

### Journey 1: First Launch and Onboarding

1. User installs FORGE, opens it for the first time.
2. Onboarding wizard activates:
   - Step 1: Detect installed CLIs (Claude Code, Codex) — auto-detect from PATH.
   - Step 2: Add at least one provider account credential (Anthropic API key or OpenAI API key). Stored in OS keychain immediately.
   - Step 3: Create first workspace — name it, pick a root directory, optionally pick a git repo.
   - Step 4: Launch first agent session — provider auto-selected from available accounts.
3. User is dropped into the workspace dashboard with one active session visible.

**Success criteria:** First agent session running within 3 minutes of install, zero manual env file editing.

---

### Journey 2: Multi-Session Parallel Work

1. User is in workspace "SaaS Project."
2. They launch Claude Code Session 1 — targeting `/src/api`.
3. They launch Claude Code Session 2 — targeting `/src/frontend`.
4. Both sessions run in parallel in split panes.
5. Session 1 hits rate limit. FORGE detects the `429` pattern in the PTY output.
6. FORGE shows a non-intrusive notification: "Rate limit detected on Anthropic Account #1. Switch to Account #2?"
7. User confirms. Session 1 restarts with Account #2 injected; terminal history is preserved in the scrollback buffer.
8. Session 2 continues unaffected.

---

### Journey 3: App Restart / Session Recovery

1. User closes FORGE with 3 workspaces open, 5 sessions active.
2. Background daemon remains running, holding PTY connections alive.
3. User reopens FORGE.
4. Workspace dashboard shows all 3 workspaces. Session tiles show live/idle status from the daemon.
5. Layout (pane positions, split ratios) is restored exactly.
6. User clicks on any session pane — instantly reconnected to the live PTY.

---

### Journey 4: Workspace Snapshot and Rollback

1. User is in workspace "Research Project."
2. They create a checkpoint snapshot: "Before refactor attempt."
3. They launch a Claude Code session and run a large automated refactoring.
4. Output looks broken. User triggers rollback.
5. Workspace filesystem is restored from snapshot (git stash or file copy depending on config).
6. Agent session is terminated cleanly. User is prompted to start a fresh session.

---

### Journey 5: TUI Mode Workflow

1. User launches FORGE in TUI mode via `nexus --tui` or sets TUI as default.
2. Terminal fills the entire screen. Top bar shows workspace tabs.
3. User presses `Ctrl+W N` to create a new workspace.
4. User presses `Ctrl+S L` to launch a session in the current workspace.
5. User presses `Ctrl+P` to open the command palette: types "switch account" → selects account.
6. All navigation is keyboard-driven. Mouse is opt-in.

---

## 8. Functional Requirements

### 8.1 Workspace Management

| ID | Requirement | Priority |
|---|---|---|
| FR-WS-01 | Create a named workspace with a root directory, description, icon, and color tag | Must Have |
| FR-WS-02 | Delete a workspace (with confirmation; warn if active sessions exist) | Must Have |
| FR-WS-03 | Rename a workspace | Must Have |
| FR-WS-04 | Duplicate a workspace (copy config, env, no sessions) | Should Have |
| FR-WS-05 | Archive a workspace (hide from main view, retain state) | Should Have |
| FR-WS-06 | Search/filter workspaces by name, tag, or recent activity | Should Have |
| FR-WS-07 | Pin workspaces to top of list | Should Have |
| FR-WS-08 | Reorder workspaces via drag-and-drop (GUI) or config (TUI) | Could Have |
| FR-WS-09 | Create workspace from a template (predefined env vars, session types, directory structure) | Should Have |
| FR-WS-10 | Export workspace config to portable JSON (credentials excluded) | Should Have |
| FR-WS-11 | Import workspace config from JSON | Should Have |
| FR-WS-12 | Assign per-workspace environment variables (stored encrypted at rest) | Must Have |
| FR-WS-13 | Assign per-workspace default agent provider and account | Should Have |
| FR-WS-14 | Each workspace maintains its own shell history scope | Should Have |
| FR-WS-15 | Associate a workspace with a git repository root | Should Have |

### 8.2 Workspace Snapshots

| ID | Requirement | Priority |
|---|---|---|
| FR-SNAP-01 | Create a named snapshot of a workspace's current file state (via git stash or tar archive) | Should Have |
| FR-SNAP-02 | List all snapshots for a workspace with timestamps and notes | Should Have |
| FR-SNAP-03 | Restore a workspace to a prior snapshot | Should Have |
| FR-SNAP-04 | Delete a snapshot | Should Have |
| FR-SNAP-05 | Auto-snapshot before every workspace launch (configurable) | Could Have |
| FR-SNAP-06 | View diff between current state and a snapshot | Could Have |

### 8.3 Session Management

| ID | Requirement | Priority |
|---|---|---|
| FR-SS-01 | Launch a new agent session (Claude Code or Codex CLI) within a workspace | Must Have |
| FR-SS-02 | Stop/kill an active session | Must Have |
| FR-SS-03 | Restart a session (same config, fresh PTY) | Must Have |
| FR-SS-04 | Rename a session | Must Have |
| FR-SS-05 | Pin a session within a workspace | Should Have |
| FR-SS-06 | Duplicate a session (same config, fresh PTY, separate process) | Should Have |
| FR-SS-07 | Clone a session (same config + copy of scrollback buffer) | Could Have |
| FR-SS-08 | Suspend a session (pause process, preserve state in memory) | Could Have |
| FR-SS-09 | Resume a suspended session | Could Have |
| FR-SS-10 | View session status: Running / Idle / Waiting / Rate-Limited / Stopped / Error | Must Have |
| FR-SS-11 | Assign a specific agent provider account per session | Must Have |
| FR-SS-12 | Override workspace env vars at the session level | Should Have |
| FR-SS-13 | Set a working directory override per session (scoped within workspace root) | Should Have |
| FR-SS-14 | View session metadata: start time, agent provider, account used, working dir, PID | Should Have |
| FR-SS-15 | Delete a session and its history | Must Have |
| FR-SS-16 | Reopen a recently closed session (restore config, fresh PTY) | Should Have |

### 8.4 Terminal / PTY

| ID | Requirement | Priority |
|---|---|---|
| FR-PTY-01 | Render a fully functional terminal emulator (xterm-256color compatible) per session | Must Have |
| FR-PTY-02 | Support copy/paste within terminal panes | Must Have |
| FR-PTY-03 | Support mouse reporting (click, scroll) in terminal | Should Have |
| FR-PTY-04 | Allow font size adjustment per pane | Should Have |
| FR-PTY-05 | Preserve scrollback buffer per session (configurable size, default 10,000 lines) | Must Have |
| FR-PTY-06 | Support terminal color themes (dark/light, custom) | Should Have |
| FR-PTY-07 | Allow PTY resize when pane is resized (SIGWINCH propagation) | Must Have |
| FR-PTY-08 | Sessions remain alive in daemon even when GUI is closed | Must Have |
| FR-PTY-09 | Reconnect GUI to live PTY after app restart | Must Have |

### 8.5 Layout Management (GUI Mode)

| ID | Requirement | Priority |
|---|---|---|
| FR-LY-01 | Support split-pane layout (horizontal and vertical splits) | Must Have |
| FR-LY-02 | Support drag-and-drop pane repositioning | Should Have |
| FR-LY-03 | Support resizable panes via drag handles | Must Have |
| FR-LY-04 | Save layout configuration per workspace | Must Have |
| FR-LY-05 | Provide layout presets: Single, Side-by-Side, Quad, Focus+Sidebar | Should Have |
| FR-LY-06 | Full-screen / zoom mode for a single pane (press once to zoom, press again to restore) | Should Have |
| FR-LY-07 | Restore layout on workspace open | Must Have |
| FR-LY-08 | Grid arrangement mode | Could Have |

### 8.6 Account Management

| ID | Requirement | Priority |
|---|---|---|
| FR-ACC-01 | Add multiple Anthropic accounts (API key + label) | Must Have |
| FR-ACC-02 | Add multiple OpenAI accounts (API key + label) | Must Have |
| FR-ACC-03 | Store all credentials in OS-native keychain (never plaintext) | Must Have |
| FR-ACC-04 | Label accounts (e.g. "Anthropic Personal", "Anthropic Work Trial") | Must Have |
| FR-ACC-05 | Delete an account | Must Have |
| FR-ACC-06 | Switch account for an active session with one click/shortcut | Must Have |
| FR-ACC-07 | Auto-detect rate limit signals from PTY output; show switch prompt | Should Have |
| FR-ACC-08 | Configure fallback account order per provider (for auto-switch) | Should Have |
| FR-ACC-09 | Per-workspace default account assignment | Should Have |
| FR-ACC-10 | Per-session account binding | Must Have |
| FR-ACC-11 | Show which account is active per session in session metadata | Must Have |
| FR-ACC-12 | Mask credential display in all UI surfaces | Must Have |

### 8.7 Cost and Usage Tracking

| ID | Requirement | Priority |
|---|---|---|
| FR-COST-01 | Parse token usage from agent CLI output (where available) and record per session | Should Have |
| FR-COST-02 | Aggregate token usage per workspace and per account | Should Have |
| FR-COST-03 | Estimate API cost using configurable price-per-token rates | Could Have |
| FR-COST-04 | Show usage summary panel in workspace view | Should Have |
| FR-COST-05 | Export usage report as CSV | Could Have |

### 8.8 Process Monitor

| ID | Requirement | Priority |
|---|---|---|
| FR-PM-01 | Show CPU/memory usage per session process | Should Have |
| FR-PM-02 | Set soft resource limits per session (notify when exceeded) | Could Have |
| FR-PM-03 | Kill a session from the process monitor | Should Have |
| FR-PM-04 | Show daemon health status | Should Have |

### 8.9 Session Logs and Activity

| ID | Requirement | Priority |
|---|---|---|
| FR-LOG-01 | Persist structured session activity logs (start, stop, restart, account switch events) | Must Have |
| FR-LOG-02 | Store terminal scrollback as searchable log | Should Have |
| FR-LOG-03 | Full-text search across session logs | Should Have |
| FR-LOG-04 | Filter logs by workspace, session, date range | Should Have |
| FR-LOG-05 | Session timeline view: ordered list of notable events per session | Could Have |
| FR-LOG-06 | Terminal session replay (asciinema-compatible recording) | Could Have |
| FR-LOG-07 | Export session log as text or JSON | Should Have |

### 8.10 Git Worktree Integration

| ID | Requirement | Priority |
|---|---|---|
| FR-GIT-01 | Detect if workspace root is a git repository | Should Have |
| FR-GIT-02 | Create a git worktree per session (optional, user-configured) | Should Have |
| FR-GIT-03 | Show current branch per session in session metadata | Should Have |
| FR-GIT-04 | Warn when two sessions point to same worktree and same files | Should Have |
| FR-GIT-05 | Cleanup worktrees when sessions are deleted | Should Have |

### 8.11 MCP Server Management

| ID | Requirement | Priority |
|---|---|---|
| FR-MCP-01 | Define MCP servers per workspace (name, URL/socket, transport) | Should Have |
| FR-MCP-02 | Inject MCP config into agent sessions that support it (Claude Code via CLAUDE.md or env) | Should Have |
| FR-MCP-03 | Start/stop managed MCP server processes per workspace | Could Have |
| FR-MCP-04 | View MCP server health per workspace | Could Have |

### 8.12 Search

| ID | Requirement | Priority |
|---|---|---|
| FR-SEARCH-01 | Global search across workspaces, session names, and log content | Should Have |
| FR-SEARCH-02 | Command palette with fuzzy search (Ctrl+P or Cmd+P) | Must Have |
| FR-SEARCH-03 | Quick-jump to any workspace or session via palette | Must Have |

### 8.13 FORGE CLI (`@forge-agent/cli`)

The CLI is a lightweight npm/bun package that controls the daemon and exposes power-user commands without opening the GUI or TUI.

| ID | Requirement | Priority |
|---|---|---|
| FR-CLI-01 | `forge status` — show daemon health, active workspace and session count | Must Have |
| FR-CLI-02 | `forge sessions` — list all sessions across all workspaces in a table | Must Have |
| FR-CLI-03 | `forge start <session-id>` — start a stopped session | Must Have |
| FR-CLI-04 | `forge stop <session-id>` — stop a running session | Must Have |
| FR-CLI-05 | `forge switch-account <session-id> <account-label>` — switch account from terminal | Must Have |
| FR-CLI-06 | `forge workspaces` — list all workspaces | Must Have |
| FR-CLI-07 | `forge doctor` — diagnose setup: check CLIs on PATH, keychain access, daemon health, pipe availability | Must Have |
| FR-CLI-08 | `forge logs <session-id>` — tail structured logs for a session | Should Have |
| FR-CLI-09 | `forge snapshot create <workspace-id> --note "..."` — create a workspace snapshot | Should Have |
| FR-CLI-10 | `forge init` — scaffold a `forge.workspace.json` config file interactively | Should Have |
| FR-CLI-11 | Shell completions: auto-generated for bash, zsh, fish, PowerShell | Should Have |
| FR-CLI-12 | `FORGE_HOME` env var to override default data directory | Should Have |
| FR-CLI-13 | `forge export <workspace-id>` — export workspace config to stdout as JSON | Could Have |
| FR-CLI-14 | Machine-readable output: all commands support `--json` flag | Should Have |

### 8.14 Onboarding

| ID | Requirement | Priority |
|---|---|---|
| FR-OB-01 | Auto-detect installed CLIs on PATH at startup | Must Have |
| FR-OB-02 | Guided wizard for first account setup and first workspace creation | Must Have |
| FR-OB-03 | Show "Empty State" guidance when no workspaces or sessions exist | Must Have |
| FR-OB-04 | Keyboard shortcut cheatsheet overlay accessible any time | Should Have |

### 8.15 Notifications

| ID | Requirement | Priority |
|---|---|---|
| FR-NOTIF-01 | Desktop notification when a session completes a long-running task (idle detection) | Should Have |
| FR-NOTIF-02 | Desktop notification when rate limit is detected | Should Have |
| FR-NOTIF-03 | In-app toast notifications for session events | Must Have |
| FR-NOTIF-04 | Configurable notification preferences per workspace | Could Have |

---

## 9. Non-Functional Requirements

| ID | Category | Requirement | Priority |
|---|---|---|---|
| NFR-01 | Performance | App startup to usable state in < 2 seconds on mid-range hardware | Must Have |
| NFR-02 | Performance | PTY input latency < 10ms round trip | Must Have |
| NFR-03 | Performance | Support 16+ simultaneous active PTY sessions without noticeable lag | Must Have |
| NFR-04 | Reliability | Daemon uptime ≥ 99.9% under normal usage (no crashes on malformed agent output) | Must Have |
| NFR-05 | Reliability | Zero data loss on unexpected app exit (crash-safe autosave ≤ 1s interval) | Must Have |
| NFR-06 | Security | No credentials stored outside OS keychain | Must Have |
| NFR-07 | Security | No credentials ever written to log files | Must Have |
| NFR-08 | Compatibility | Works on Windows 10 1903+ and Windows 11 | Must Have |
| NFR-09 | Compatibility | No changes to installed CLIs' own config files | Must Have |
| NFR-10 | Maintainability | All inter-module communication via typed interfaces (no `any` in TS, no raw `interface{}` in Go/Rust) | Must Have |
| NFR-11 | Accessibility | App is navigable without mouse in GUI mode (keyboard focus management) | Should Have |
| NFR-12 | Installability | Single installer binary (NSIS or MSI); no prerequisites for end user | Must Have |
| NFR-13 | Updates | Auto-update via Tauri updater or custom update channel, with rollback support | Should Have |
| NFR-14 | Size | Installed app footprint < 200MB | Should Have |
| NFR-15 | Localization | UI strings in English; i18n-ready architecture (no hardcoded strings) | Could Have |
| NFR-16 | Distribution | `npx @forge-agent/tui` cold-start (binary already cached) to TUI visible in < 3 seconds | Must Have |
| NFR-17 | Distribution | npm package installs correct platform binary; no user action needed for platform detection | Must Have |
| NFR-18 | Distribution | TUI and CLI npm packages have zero runtime npm dependencies (binary-only) | Must Have |
| NFR-19 | Compatibility | `forge` CLI works with Node.js 18+ and bun 1.0+ | Must Have |
| NFR-20 | Versioning | TUI, CLI, GUI, and daemon always published at the same semver; version mismatch shows clear error | Must Have |

---

## 10. Workspace Model

### 10.1 Definition

A **Workspace** is the primary unit of isolation in FORGE. It represents one developer context — typically one project, one codebase, or one area of concern.

Every workspace is a configuration envelope containing:

```
WorkspaceConfig {
  id: UUID
  name: string
  rootDirectory: AbsolutePath
  icon: string (emoji or custom icon)
  color: HexColor
  tags: string[]
  description: string
  defaultProvider: ProviderType
  defaultAccountId: AccountID | null
  envVars: EncryptedKVMap
  mcpServers: MCPServerConfig[]
  sessionTemplates: SessionTemplate[]
  gitConfig: WorkspaceGitConfig
  snapshotPolicy: SnapshotPolicy
  resourceLimits: ResourceLimits
  createdAt: Timestamp
  updatedAt: Timestamp
  lastOpenedAt: Timestamp
  archived: boolean
}
```

### 10.2 Isolation Guarantees

Each workspace guarantees the following isolation:

| Isolation Domain | Mechanism |
|---|---|
| Filesystem context | Sessions launch with `cwd` set to workspace root or session-level override |
| Environment variables | Workspace env vars injected into PTY process at launch; not shared across workspaces |
| Credentials | Per-session account binding from per-workspace defaults |
| Terminal sessions | Each session is an independent PTY owned by the daemon |
| Git state | Optional git worktree per session; prevents branch conflicts |
| Logs | Logs namespaced by workspace ID and session ID |
| MCP servers | MCP server configs are scoped per workspace |
| Layout | Layout configuration is persisted per workspace ID |
| Settings | Session-level settings override workspace defaults; workspace defaults override global |

**What isolation does NOT guarantee:**
- Filesystem-level access control — if two workspaces share the same root directory, agent sessions can still see each other's files. Users should assign distinct root directories per workspace or use git worktrees.
- Network isolation — there is no network namespace separation. All sessions share the same OS network stack.
- Process isolation beyond PTY — FORGE does not sandbox agents in containers by default (Docker/devcontainer support is a future feature).

### 10.3 Workspace Lifecycle

```
Created → Active ↔ Archived → Deleted
              ↓
         Snapshot(s)
```

- **Active:** Visible in dashboard. Sessions can be created inside it.
- **Archived:** Hidden from main view. State preserved. No new sessions by default.
- **Deleted:** Config and logs deleted. Session PTYs terminated. Snapshots optionally retained.

### 10.4 Directory Semantics

FORGE stores its own workspace metadata separately from the user's project files:

```
%APPDATA%\FORGE\workspaces\{workspace-id}\
  meta.json          # workspace config (non-sensitive fields)
  sessions\          # per-session metadata and log files
  snapshots\         # workspace snapshots (if filesystem-based)
  layout.json        # UI layout config
  activity.log       # structured event log
```

Sensitive fields (env vars, account bindings) are stored in the OS keychain or an encrypted SQLite database with the encryption key stored in the keychain.

---

## 11. Session Model

### 11.1 Definition

A **Session** is one instance of a running or paused agent CLI process within a workspace.

```
SessionConfig {
  id: UUID
  workspaceId: UUID
  name: string
  provider: ProviderType            // CLAUDE_CODE | CODEX | CUSTOM
  accountId: AccountID
  command: string                   // e.g. "claude" or "codex"
  args: string[]
  workingDirectory: AbsolutePath    // within workspace root
  envOverrides: EncryptedKVMap      // session-level env overrides
  gitWorktree: string | null
  pinned: boolean
  createdAt: Timestamp
  lastActiveAt: Timestamp
}
```

```
SessionState {
  sessionId: UUID
  status: SessionStatus             // RUNNING | IDLE | WAITING | RATE_LIMITED | STOPPED | ERROR | SUSPENDED
  pid: number | null
  ptyId: string                     // daemon-assigned PTY handle
  scrollbackSize: number
  lastExitCode: number | null
  accountLastUsed: AccountID | null
  resourceUsage: ResourceSnapshot | null
  tokenUsage: TokenUsage | null
}
```

### 11.2 Session Lifecycle

```
Created → Starting → Running ↔ Idle ↔ Waiting
                          ↓         ↓
                      Rate-Limited ← (auto-detected)
                          ↓
                    AccountSwitched → Running
                          ↓
                       Stopped
                          ↓
                       Deleted
```

Transition rules:
- `Running → Idle`: PTY has been quiet for a configurable idle timeout (default: 30s)
- `Idle → Running`: User input or agent output detected
- `Running/Idle → Rate-Limited`: FORGE detects rate-limit pattern in PTY output (HTTP 429, or specific CLI error strings from known providers)
- `Rate-Limited → Running`: User switches account; daemon restarts the CLI process with new credentials injected
- `Running/Idle → Stopped`: User kills session or process exits
- `Stopped → Deleted`: User explicitly deletes session

### 11.3 Rate Limit Detection

FORGE maintains a per-provider list of rate-limit patterns to match against PTY output:

| Provider | Detection Patterns |
|---|---|
| Claude Code | `"rate_limit_error"`, `"429"`, `"overloaded_error"`, `"Too many requests"` |
| Codex CLI | `"429"`, `"rate_limit_exceeded"`, `"insufficient_quota"` |

When a match is found, the session state changes to `RATE_LIMITED` and a notification is shown. The session process is NOT automatically killed — the user is prompted to switch accounts. Upon confirmation, FORGE:
1. Terminates the current PTY process gracefully (SIGTERM → 5s → SIGKILL)
2. Launches a new PTY with the replacement account credentials injected as env vars
3. Restores the scrollback buffer view
4. Logs the account switch event with timestamp

### 11.4 Session Persistence via Daemon

Sessions are managed by the **FORGE daemon**, a background process that survives GUI close:

- Daemon starts on first app launch (or on system startup if autostart is enabled)
- Daemon runs as a Windows Service (or background process with system tray icon) on Windows
- GUI connects to daemon via local IPC (named pipe on Windows)
- When GUI closes: daemon continues running all PTYs
- When GUI reopens: GUI queries daemon for live session states and reconnects
- If daemon crashes: recovery procedure logs the crash, attempts restart, marks sessions as `ERROR`

This architecture means: **closing FORGE window does not kill running agent sessions.** Users can deliberately stop sessions; closing the window merely detaches the UI.

---

## 12. Account Management Model

### 12.1 Account Definition

```
Account {
  id: UUID
  label: string                     // user-defined, e.g. "Anthropic Personal"
  provider: ProviderType
  credentialRef: KeychainReference  // pointer into OS keychain, never the key itself
  isActive: boolean
  addedAt: Timestamp
  lastUsedAt: Timestamp | null
}
```

### 12.2 Credential Storage Architecture

FORGE uses a **two-layer credential system**:

1. **OS Keychain** (primary): Windows Credential Store, macOS Keychain, libsecret on Linux. API keys stored here directly.
2. **Encrypted SQLite** (overflow): For storing non-secret account metadata and fallback order preferences. Key for this database stored in OS Keychain.

The API key is **never**:
- Written to any log file
- Stored in `localStorage` or any browser storage
- Exported in workspace configs
- Visible in any UI surface beyond a masked preview (e.g., `sk-ant-...***`)

### 12.3 Per-Provider Credential Injection

When launching a session, FORGE injects credentials as process environment variables into the PTY process at spawn time. The keys are not persisted to disk in plaintext:

| Provider | Env Var Injected |
|---|---|
| Claude Code | `ANTHROPIC_API_KEY` |
| Codex CLI | `OPENAI_API_KEY` |
| Custom | User-defined key/value |

The PTY process inherits these env vars at spawn. They are not written to the workspace's `.env` file or any shell profile.

### 12.4 Account Switching UX

**Manual switch:** User opens the Account Switcher panel (hotkey: `Ctrl+Shift+A`), sees a list of available accounts for the current session's provider, and selects one. The session restarts with the new account.

**Prompted switch (rate limit detected):** A non-blocking toast notification appears at the bottom of the affected session pane: `"Rate limit detected · Switch to 'Anthropic Work'?"` with Dismiss / Switch actions.

**Automatic fallback switch (opt-in):** User can configure a fallback account priority list per provider. When rate limit is auto-detected, FORGE automatically switches to the next available account without prompting.

### 12.5 Account Health

FORGE will show a visual indicator per account:
- **Green:** Last used successfully, no known errors
- **Yellow:** Rate-limited recently (cooldown in progress)
- **Red:** Authentication failure or quota exhausted
- **Gray:** Not used recently, status unknown

---

## 13. UI/UX Requirements

### 13.1 Application Shell

The GUI application shell includes:

```
┌─────────────────────────────────────────────────────────┐
│  FORGE  [Workspaces] [Active Sessions] [Accounts] [⚙]  │
├───────────────┬─────────────────────────────────────────┤
│               │                                         │
│  Workspace    │           Workspace Canvas              │
│  Sidebar      │  (split panes with terminal sessions)   │
│               │                                         │
│  [WS List]    │  ┌──────────────┬──────────────┐       │
│  + New WS     │  │  Session 1   │  Session 2   │       │
│               │  │  (Claude)    │  (Codex)     │       │
│  [Sessions]   │  │              │              │       │
│  in current   │  ├──────────────┴──────────────┤       │
│  workspace    │  │        Session 3             │       │
│               │  │        (Claude Code)         │       │
│  [+Session]   │  │                              │       │
│               │  └──────────────────────────────┘       │
│  [Process     │                                         │
│   Monitor]    │                                         │
└───────────────┴──────────────────────────────────────────┘
│  Status Bar: Daemon status • Active sessions: 3 • Cost: $0.42 today │
└─────────────────────────────────────────────────────────────────────┘
```

### 13.2 Workspace Dashboard

- **Workspace list sidebar** — scrollable list of all workspaces. Each entry shows: name, icon/color, session count, last active time.
- **Workspace canvas** — the main editing area showing active sessions for the selected workspace.
- **Context menu per workspace** — right-click: Open, Rename, Duplicate, Archive, Snapshot, Delete.

### 13.3 Session Tiles / Panes

Each session pane includes:
- Full terminal emulator (xterm.js)
- Session header bar showing: name, provider icon, account label, status badge, working directory, action buttons (Restart, Stop, Settings, Full-screen)
- Resizable via drag handles
- Color-coded border per session status (green=running, yellow=idle, orange=rate-limited, red=error)

### 13.4 Session List (Sidebar)

Shows all sessions in the current workspace:
- Session name, provider icon, status badge
- Account in use
- Quick actions: focus pane, restart, stop
- Drag to reorder

### 13.5 Command Palette

- Activated with `Ctrl+P` (Windows/Linux) / `Cmd+P` (macOS)
- Fuzzy search across: workspaces, sessions, commands, settings, accounts
- Previews available for sessions (scrollback thumbnail)
- Recent commands surfaced at top

### 13.6 Account Switcher Panel

- Activated via `Ctrl+Shift+A` or from session header
- Shows accounts grouped by provider
- Each account shows: label, masked key, status indicator, last used time
- One-click switch, with confirmation dialog if current session has unsaved state

### 13.7 Usage / Cost Panel

- Accessible via status bar or `Ctrl+Shift+U`
- Shows: total token usage today, per-session breakdown, estimated cost at current pricing
- Time range selector: Today, This Week, This Month, Custom
- Per-account breakdown

### 13.8 Process Monitor

- Accessible via status bar or `Ctrl+Shift+M`
- Table: session name, PID, CPU %, Memory (MB), PTY buffer size, status
- Kill, Restart actions inline

### 13.9 Settings Panel

Categories:
- **General:** Theme, startup behavior, auto-update, language
- **Accounts:** Add/remove/edit accounts, fallback order
- **Workspaces:** Default template, snapshot policy
- **Terminal:** Font, font size, scrollback size, cursor style, theme
- **Notifications:** Which events trigger desktop/in-app notifications
- **Shortcuts:** Keybinding customization
- **Advanced:** Daemon settings, log verbosity, debug mode

### 13.10 Design System

- **Theme:** Dark by default, light mode available; uses system theme by default
- **Typography:** JetBrains Mono for terminal content; Inter or Geist for UI chrome
- **Color palette:** Follows a developer-tool aesthetic — low contrast background, accent for interactive elements, semantic colors for session status
- **Animation:** Subtle; no animations longer than 150ms. No bouncing, no spring animations in functional UI.
- **Density:** Information-dense but not cluttered. Default to compact mode; relaxed mode available in settings.

---

## 14. Terminal / TUI Requirements

### 14.1 TUI Mode Overview

TUI mode renders FORGE entirely within a terminal window. It is launched via:

```
nexus --tui
# or set as default
nexus config set mode tui
```

The TUI shares the same daemon and data layer as the GUI.

### 14.2 TUI Layout

```
FORGE  [WS: SaaS Project ▾]  Sessions: 3  Rate: OK  Cost: $0.42
━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
┌────────────────────────────┬──────────────────────────────────┐
│ ● Session 1 (Claude)       │  ● Session 2 (Codex)             │
│ Working: /src/api          │  Working: /src/frontend          │
│─────────────────────────── │──────────────────────────────────│
│ $ claude --dangerously-... │ $ codex "Add a search bar"       │
│ > Working on endpoint...   │ > Generating component...        │
│ >                          │ >                                │
└────────────────────────────┴──────────────────────────────────┘
 ─────────────────── Session 3 (Claude) ─────────────────────────
│ $ claude "Write test suite for utils.ts"                       │
│ > Running tests...                                             │
└────────────────────────────────────────────────────────────────┘
[Ctrl+P: Palette] [Ctrl+W: Workspaces] [Ctrl+S: Sessions] [?:Help]
```

### 14.3 TUI Keyboard Shortcuts

| Key | Action |
|---|---|
| `Ctrl+P` | Open command palette |
| `Ctrl+W N` | New workspace |
| `Ctrl+W [1-9]` | Switch to workspace by index |
| `Ctrl+W Tab` / `Ctrl+W Shift+Tab` | Next/prev workspace |
| `Ctrl+S N` | New session in current workspace |
| `Ctrl+S K` | Kill focused session |
| `Ctrl+S R` | Restart focused session |
| `Tab` | Cycle focus between panes |
| `Alt+←/→/↑/↓` | Move focus between panes |
| `Alt+Shift+←/→` | Resize focused pane |
| `Ctrl+Z` | Create horizontal split |
| `Ctrl+X` | Create vertical split |
| `Ctrl+Q` | Close focused pane (detach session; session stays alive in daemon) |
| `Ctrl+Shift+A` | Open account switcher |
| `Ctrl+Shift+L` | View session log |
| `Ctrl+Shift+M` | Process monitor |
| `?` (outside terminal focus) | Shortcut cheatsheet |
| `Ctrl+B` (configurable) | Meta key prefix (tmux-compatible mode, opt-in) |

### 14.4 TUI / GUI Feature Parity

| Feature | GUI | TUI |
|---|---|---|
| Create/manage workspaces | ✓ | ✓ |
| Launch/stop/restart sessions | ✓ | ✓ |
| Account switching | ✓ | ✓ |
| Rate limit detection | ✓ | ✓ |
| Session logs | ✓ | ✓ |
| Layout splits | ✓ | ✓ |
| Command palette | ✓ | ✓ |
| Workspace snapshots | ✓ | ✓ (less visual) |
| Cost/usage panel | ✓ | ✓ (inline in status bar + panel) |
| Process monitor | ✓ | ✓ |
| Drag and drop layout | ✓ | ✗ (keyboard-only) |
| Session thumbnail preview | ✓ | ✗ |
| Visual diff viewer | ✓ (v2) | ✗ |

---

## 15. Security Requirements

### 15.1 Credential Security

| Requirement | Implementation |
|---|---|
| API keys stored in OS keychain only | Windows Credential Store / macOS Keychain / libsecret (Linux) via `keyring` Rust crate |
| No plaintext credential files | FORGE creates no `.env`, `.config`, or shell profile entries for credentials |
| Credential reference model | Internal IDs reference keychain entries; the key material never flows through FORGE's business logic |
| Credential injection scope | API keys injected only at PTY spawn time, scoped to that process's env |
| Key rotation | Updating an account in FORGE updates the keychain entry; old key is replaced atomically |

### 15.2 Session Isolation

- Each PTY runs as a child process of the daemon, not as its own user or in a separate privilege context (no mandatory access control in MVP).
- Sessions run with the same OS user as the daemon. Workspace-level file isolation is the user's responsibility via directory structure.
- Future: Docker/devcontainer per-session isolation (v2).

### 15.3 Secure Logging

- Log sanitization: All log writers pass output through a credential redaction filter. Patterns matching known key formats (e.g., `sk-ant-api03-...`, `sk-...`) are replaced with `[REDACTED]`.
- Log files stored in `%APPDATA%\FORGE\logs\` with 600 permissions (read/write for owner only).
- Users can opt into log export; export strips credential patterns before writing.

### 15.4 IPC Security

- GUI-to-daemon communication via local named pipe (Windows: `\\.\pipe\nexus-daemon`).
- Pipe access restricted to the current user's SID on Windows.
- No network-accessible API exposed by daemon (localhost bind blocked in MVP).

### 15.5 Update Security

- Auto-updates served over HTTPS with signature verification (Ed25519).
- Downloaded updates verified before installation.
- On verification failure: download is discarded and user is warned.
- Rollback to previous version supported via keeping prior installation.

### 15.6 Plugin Security (Future Path)

When the plugin system is introduced (v2+), plugins will be:
- Sandboxed in a subprocess or WebWorker
- Granted only explicitly declared permissions
- Not given access to credential storage APIs directly
- Submitted to a review registry (no direct install from arbitrary URLs in default config)

### 15.7 Environment Variable Handling

- Workspace-level env vars (non-credential, e.g. `NODE_ENV=development`) stored in encrypted SQLite.
- The encryption key for the SQLite database is stored in the OS keychain.
- Users should not store raw API keys in workspace env vars; FORGE will warn if a value matches a known key pattern and suggest moving it to the Accounts manager.

---

## 16. Reliability and Recovery Requirements

### 16.1 Crash-Safe Autosave

- Workspace config and session metadata written to SQLite on every state change.
- SQLite WAL mode enabled: writes are atomic, no corruption on mid-write crash.
- GUI state (layout, focus) auto-saved every 1 second via debounced write.
- On crash, next launch reads last-known-good state from SQLite and daemon.

### 16.2 Daemon Recovery

| Scenario | Recovery Behavior |
|---|---|
| GUI crashes, daemon alive | GUI reconnects on reopen; sessions unaffected |
| Daemon crashes, GUI open | GUI detects disconnection, shows error bar, attempts daemon restart, reconnects |
| Both crash | On next launch: daemon restarts, sessions that were running are shown as STOPPED (PTYs cannot survive a daemon crash); session configs preserved, user can restart |
| OS-level crash/reboot | Daemon starts on system startup if autostart enabled; sessions shown as STOPPED; configs preserved |

### 16.3 Session Recovery

FORGE cannot bring back live PTY state after a daemon crash (PTYs are OS processes; they die with the daemon). However:
- Session **config** is always persisted. User can re-launch any session with one click.
- **Scrollback history** is persisted to disk periodically (configurable, default: every 30s) and after every session pause/stop.
- **Activity log** records what commands were run and key events.

### 16.4 Workspace Integrity

- Workspace configs are backed up to `workspace-meta.bak.json` before every write.
- If the primary config is corrupted (JSON parse failure), the backup is used automatically.
- File-based snapshots are stored outside the workspace root to survive catastrophic directory operations.

### 16.5 Graceful Shutdown

On app quit signal:
1. GUI sends shutdown request to daemon.
2. Daemon flushes all scrollback buffers to disk.
3. Daemon writes final session state to SQLite.
4. If user configured "stop sessions on quit": SIGTERM sent to all agent processes, then SIGKILL after 10s timeout.
5. If user configured "keep sessions alive on quit": daemon continues running, detaches from GUI.
6. GUI window closes.

### 16.6 Update Strategy

- In-place updates with rollback support (Tauri updater or custom update mechanism).
- Database migrations run on startup; migrations are additive (no destructive schema changes without explicit user consent and backup).
- If migration fails: app falls back to safe read-only mode and prompts user to report issue.

### 16.7 Observability

- Structured JSON logs for all daemon operations: `%APPDATA%\FORGE\logs\daemon-YYYY-MM-DD.jsonl`
- Log levels: ERROR, WARN, INFO, DEBUG (default: INFO)
- Log rotation: daily, retain 30 days
- Crash reports: collected locally; user opt-in for remote submission to Sentry or similar

---

## 17. Performance Requirements

### 17.1 Startup

| Metric | Target |
|---|---|
| Cold app start → usable workspace dashboard | < 2 seconds |
| Daemon start → ready for connections | < 1 second |
| First PTY session launched after workspace open | < 500ms |

### 17.2 Terminal Rendering

| Metric | Target |
|---|---|
| PTY input-to-render latency | < 10ms p99 |
| Scrollback render for 10,000 lines | < 100ms |
| Scrollback scroll performance (60fps) | No frame drops on typical content |

### 17.3 Multi-Session Scalability

| Metric | Target |
|---|---|
| Active simultaneous PTY sessions (no degradation) | 16 |
| Active simultaneous PTY sessions (degraded gracefully) | 32 |
| Memory per idle session | < 50MB |
| Memory per active session | < 100MB |
| Total app memory (16 sessions) | < 1.5GB |

### 17.4 Search

| Metric | Target |
|---|---|
| Command palette response (fuzzy search) | < 50ms |
| Log search across 1M lines | < 2 seconds |

---

## 18. Cross-Platform Requirements

### 18.1 Priority Order

1. **Windows 10 / 11** — MVP target
2. **macOS 12+** — v1.1
3. **Ubuntu 22.04+ / Debian-based Linux** — v1.2

### 18.2 Windows-Specific Considerations

| Area | Windows Detail |
|---|---|
| PTY | Windows ConPTY (available since Windows 10 1903); use `portable-pty` Rust crate |
| Credential store | Windows Credential Store (DPAPI-backed); `windows-credential-store` |
| IPC | Named Pipes (`\\.\pipe\nexus-daemon`) |
| Process management | `CTRL+C` via `GenerateConsoleCtrlEvent`; `TerminateProcess` for force kill |
| Packaging | NSIS installer (`.exe`) or WiX MSI (`.msi`) |
| Autostart | Windows Task Scheduler or registry Run key |
| File paths | UNC paths handled; backslash vs forward slash normalized |
| Font | Cascadia Code / Cascadia Mono (bundled as fallback) |

### 18.3 macOS-Specific Considerations

| Area | macOS Detail |
|---|---|
| PTY | POSIX PTY via `openpty`; `portable-pty` Rust crate |
| Credential store | macOS Keychain Services |
| IPC | Unix domain socket (`/tmp/nexus-daemon.sock`) |
| Packaging | `.dmg` with `.app` bundle; notarized |
| Autostart | Launch Agent plist |
| Keyboard shortcuts | Use Cmd instead of Ctrl for macOS conventions |
| Path differences | Case-sensitivity depends on filesystem; normalize comparisons |

### 18.4 Linux-Specific Considerations

| Area | Linux Detail |
|---|---|
| PTY | POSIX PTY |
| Credential store | `libsecret` (GNOME Keyring / KWallet) with plaintext fallback + warning |
| IPC | Unix domain socket |
| Packaging | AppImage (primary), `.deb`, `.rpm` (secondary) |
| Autostart | systemd user service or XDG autostart |
| Display | Wayland (primary) and X11 support via Tauri WebView |

### 18.5 Abstraction Strategy

The daemon and core business logic are written in Rust with platform-specific modules behind trait/interface boundaries:

```
trait CredentialStore { fn get(...) fn set(...) fn delete(...) }
trait PtyManager { fn spawn(...) fn resize(...) fn kill(...) }
trait IpcServer { fn listen(...) fn send(...) fn broadcast(...) }
```

Implementations: `WindowsCredentialStore`, `MacOSKeychainStore`, `LinuxSecretStore` etc.

This ensures the core domain logic is platform-agnostic; only the concrete adapters differ per OS.

---

## 19. Data Model Overview

### 19.1 SQLite Schema (Core Tables)

```
workspaces
  id TEXT PK, name TEXT, root_directory TEXT, icon TEXT, color TEXT,
  description TEXT, default_provider TEXT, default_account_id TEXT,
  git_config_json TEXT, snapshot_policy_json TEXT, resource_limits_json TEXT,
  created_at INTEGER, updated_at INTEGER, last_opened_at INTEGER, archived INTEGER

sessions
  id TEXT PK, workspace_id TEXT FK, name TEXT, provider TEXT,
  account_id TEXT, command TEXT, args_json TEXT, working_directory TEXT,
  env_overrides_ref TEXT, git_worktree TEXT, pinned INTEGER,
  created_at INTEGER, last_active_at INTEGER

session_states
  session_id TEXT PK, status TEXT, pid INTEGER, pty_id TEXT,
  scrollback_path TEXT, last_exit_code INTEGER, account_last_used TEXT,
  cpu_percent REAL, memory_mb INTEGER, token_usage_json TEXT, updated_at INTEGER

accounts
  id TEXT PK, label TEXT, provider TEXT, credential_ref TEXT,
  is_active INTEGER, fallback_order INTEGER, added_at INTEGER, last_used_at INTEGER

activity_events
  id TEXT PK, workspace_id TEXT, session_id TEXT, event_type TEXT,
  payload_json TEXT, timestamp INTEGER

workspace_snapshots
  id TEXT PK, workspace_id TEXT, name TEXT, notes TEXT,
  snapshot_type TEXT, snapshot_path TEXT, created_at INTEGER

mcp_servers
  id TEXT PK, workspace_id TEXT, name TEXT, url TEXT,
  transport TEXT, auth_ref TEXT, enabled INTEGER, created_at INTEGER

layout_configs
  workspace_id TEXT PK, layout_json TEXT, updated_at INTEGER
```

### 19.2 Sensitive Data Storage

Data classified as sensitive is never stored in SQLite in plaintext:
- API keys → OS keychain (by `credential_ref` in `accounts`)
- Workspace env vars → OS keychain or encrypted blob in SQLite
- MCP server auth tokens → OS keychain (by `auth_ref`)

Encryption key for any encrypted SQLite blobs is stored in the OS keychain under the FORGE application entry.

### 19.3 File System Layout

```
%APPDATA%\FORGE\              # Windows AppData / ~/Library/Application Support/FORGE on macOS
├── nexus.db                  # Main SQLite database
├── nexus.db-wal              # SQLite WAL file
├── scrollbacks\              # Per-session scrollback buffer files
│   └── {session-id}.scrollback
├── snapshots\                # File-based workspace snapshots
│   └── {snapshot-id}\
│       └── ...
├── logs\                     # Structured daemon and app logs
│   ├── daemon-2026-06-01.jsonl
│   └── app-2026-06-01.jsonl
├── plugins\                  # (v2) installed plugins
├── templates\                # workspace/session templates
└── update\                   # pending update packages
```

---

## 20. Integrations and Extensibility

### 20.1 Agent CLI Integrations (MVP)

| Agent | Integration Method |
|---|---|
| Claude Code | Spawn `claude` binary from PATH; inject `ANTHROPIC_API_KEY` |
| Codex CLI | Spawn `codex` binary from PATH; inject `OPENAI_API_KEY` |
| Custom shell | Spawn arbitrary command; no account injection unless configured |

### 20.2 Git Integration

- Detect `.git` in workspace root (or parent directories up to 3 levels)
- Read current branch and last commit info per session
- Optional: spawn `git worktree add` per session to prevent file conflicts
- Optional: auto-stash before snapshot, auto-pop on restore

### 20.3 MCP Server Management

Each workspace can define MCP servers that are started alongside sessions:

```
MCPServerConfig {
  id: UUID
  name: string
  command: string          // process to spawn, e.g. "npx @modelcontextprotocol/server-github"
  args: string[]
  transport: "stdio" | "sse" | "http"
  url: string | null       // for sse/http transport
  authRef: KeychainRef     // for servers requiring auth tokens
  startOnWorkspaceOpen: boolean
  injectIntoSessions: SessionSelectorPattern
}
```

Claude Code can be configured to use MCP servers via the `CLAUDE.md` file or CLI arguments. FORGE manages this injection automatically when a session is launched with MCP servers configured.

### 20.4 Provider Extensibility

Providers are defined by a typed interface. Adding a new provider (e.g., Aider, Continue.dev, GitHub Copilot CLI) requires implementing:

```rust
trait AgentProvider {
  fn name(&self) -> &str;
  fn detect_installed(&self) -> Option<PathBuf>;
  fn build_spawn_command(&self, session: &SessionConfig, account: &Account) -> Command;
  fn rate_limit_patterns(&self) -> Vec<Regex>;
  fn token_usage_patterns(&self) -> Vec<TokenUsagePattern>;
}
```

This interface is stable across versions. Built-in providers ship with FORGE; custom providers can be added via the plugin system (v2).

### 20.5 Plugin Architecture (v2 Path)

Phase 1 (MVP): No plugins. Provider extensions are first-class internal contributors only.

Phase 2 (v1.2): A read-only plugin API:
- Plugins can register custom session log parsers
- Plugins can add workspace metadata panels
- Plugins cannot access credentials or spawn processes

Phase 3 (v2): Full plugin system:
- Plugins can add new provider implementations
- Plugins can add workspace template types
- Plugin distribution via a signed registry

### 20.6 Docker / Devcontainer Support (v2)

Future capability: each session runs inside a Docker container or devcontainer spec, providing true filesystem and network isolation. Architecture:
- Session config gains `containerSpec: DevcontainerSpec | DockerRunConfig | null`
- Daemon spawns Docker container, then attaches PTY to the container's shell
- Agent CLI runs inside the container
- Workspace root mounted as volume

### 20.7 Workspace Templates

Templates allow users to create new workspaces with predefined configuration:

```
WorkspaceTemplate {
  name: string
  description: string
  icon: string
  sessionTemplates: SessionTemplate[]
  defaultEnvVars: EnvVar[]      // keys only, no values
  mcpServers: MCPServerConfig[]
  gitConfig: WorkspaceGitConfig
  layoutPreset: LayoutPresetId
}
```

Users can create their own templates from existing workspaces. Templates are stored in `%APPDATA%\FORGE\templates\`.

### 20.8 Automation Hooks (v2)

Future: lifecycle hooks for workspace/session events:
- `onSessionStart`, `onSessionStop`, `onRateLimit`, `onSnapshotCreated`
- Hooks are shell scripts or JavaScript files executed in a sandboxed subprocess

### 20.9 Local LLM Support (v2)

Provider adapters for:
- Ollama (local inference server, OpenAI-compatible API)
- LM Studio
- vLLM instances (self-hosted)

These would be added as new `AgentProvider` implementations once the CLI tools supporting them mature.

---

## 21. Analytics / Telemetry / Logging

### 21.1 Local Telemetry (Always On)

All events are stored locally in SQLite:
- Session lifecycle events: start, stop, restart, rate limit, account switch
- Account events: added, switched, deleted
- Error events: daemon crash, PTY error, keychain failure
- Usage metrics: token counts, session duration

### 21.2 Remote Telemetry (Opt-In)

Users may opt in to anonymous usage telemetry on first launch:
- No personally identifiable information
- No session content, prompts, or API keys
- Aggregated: feature usage, session counts, crash reports
- Powered by Sentry (errors) + custom lightweight event pipeline (feature usage)

**What is never collected:**
- Terminal content
- API keys or credential data
- Workspace/session names or file paths
- Agent prompts or responses

### 21.3 Structured Activity Log

Every meaningful event is written as a JSON line to `activity.log` per workspace:

```json
{"ts": 1720000000000, "type": "SESSION_STARTED", "session_id": "uuid", "provider": "CLAUDE_CODE", "account_label": "Anthropic Personal", "pid": 12345}
{"ts": 1720000060000, "type": "RATE_LIMIT_DETECTED", "session_id": "uuid", "matched_pattern": "rate_limit_error"}
{"ts": 1720000062000, "type": "ACCOUNT_SWITCHED", "session_id": "uuid", "from": "account-id-1", "to": "account-id-2"}
```

### 21.4 Daemon Logs

Structured JSON logs for all daemon operations:
```json
{"ts": "...", "level": "INFO", "module": "pty_manager", "msg": "PTY spawned", "pid": 12345, "session_id": "uuid"}
```

Log rotation: daily, 30-day retention by default.

---

## 22. Risks and Mitigations

### 22.1 High Risk

| Risk | Impact | Likelihood | Mitigation |
|---|---|---|---|
| Agent CLI binary interface changes (Claude Code / Codex) break integration | High | Medium | Provider adapters are isolated; pattern updates are small config-only changes; version pinning option per workspace |
| OS keychain unavailable or locked (e.g., headless server, CI) | High | Low | Detect keychain absence at startup, warn user, offer encrypted file fallback with explicit user consent |
| PTY compatibility issues on Windows ConPTY edge cases | High | Medium | Use `portable-pty` crate which handles ConPTY quirks; extensive Windows CI testing |
| Daemon crash losing all active PTY state | High | Low | Daemon is a simple, single-responsibility process; extensive restart/recovery logic; scrollback persisted every 30s |
| User accidentally deletes workspace with active sessions | High | Medium | Confirmation dialog with explicit typing of workspace name; soft-delete with 7-day recycle bin |

### 22.2 Medium Risk

| Risk | Impact | Likelihood | Mitigation |
|---|---|---|---|
| Rate limit pattern detection false positives triggering unwanted account switches | Medium | Medium | Rate limit detection is advisory only; auto-switch requires explicit opt-in; patterns are conservative |
| Scrollback buffer growing too large (memory) | Medium | Medium | Configurable scrollback limit; oldest lines evicted; disk spillover option |
| Two sessions writing to the same git branch (file conflicts) | Medium | High | Clear warning in session UI when sessions share working directory + branch; git worktree option prominently featured |
| App update breaks existing workspace configs | Medium | Low | Schema version tracking; migrations tested against golden fixtures; rollback support |
| Tauri WebView version differences between OS causing UI bugs | Medium | Low | Pin WebView version via bundled WebView2 on Windows; test matrix on CI |

### 22.3 Low Risk

| Risk | Impact | Likelihood | Mitigation |
|---|---|---|---|
| Competitive product from Anthropic or OpenAI directly | Medium | Low | FORGE adds multi-provider, multi-account value that single-vendor tools won't offer |
| Users mistakenly treating FORGE as an agentic orchestrator | Low | Medium | Onboarding copy and docs are explicit: FORGE orchestrates CLI sessions, it is not an agent |
| Heavy resource usage degrading dev machine | Low | Medium | Resource limits per session; process monitor visible in status bar; daemon is lightweight Rust process |

---

## 23. Open Questions

| ID | Question | Owner | Target Resolution |
|---|---|---|---|
| OQ-01 | Should the daemon run as a Windows Service or as a tray-icon background process? Service requires elevated install; tray process is simpler but less reliable. | Engineering | Before architecture finalization |
| OQ-02 | What is the right UX for workspace root directory selection — file picker or manual path entry? Should we support relative paths? | Product | Design review |
| OQ-03 | Should scrollback persistence be opt-in (privacy concern: users may not want terminal output stored on disk) or opt-out? | Product/Legal | Before beta |
| OQ-04 | Is git worktree creation per-session automatic or requires explicit user action? Automatic worktrees can clutter repos. | Product | User research |
| OQ-05 | What is the right level of granularity for cost tracking — per-session, per-workspace, per-day, all three? Parsing token counts from CLI output is fragile. | Engineering | Spike required |
| OQ-06 | Should FORGE support multiple simultaneous users on the same machine (multi-user Windows install)? | Product | v1 decision |
| OQ-07 | How should the TUI version handle terminal resizing when the outer terminal is resized? Full re-render vs partial update. | Engineering | Before TUI implementation |
| OQ-08 | Should workspace templates be shareable (e.g., public GitHub repo of templates)? | Product | v1.1 discussion |
| OQ-09 | What CLI version requirements should be documented? Should FORGE enforce minimum versions of Claude Code / Codex? | Engineering | CLI compatibility matrix |
| OQ-10 | Should the app support running as a remote headless server (for team use from a remote machine)? | Product | v2 discussion |

---

## 24. Success Metrics

### 24.1 Adoption Metrics

| Metric | Target (3 months post-launch) |
|---|---|
| Active daily users | 500+ |
| Workspaces created per user (median) | 3+ |
| Sessions per workspace (median) | 2+ |
| Accounts per user (median) | 2+ |
| Retention (D30) | > 40% |
| npm weekly downloads (`@forge-agent/tui`) | 1,000+ (3 months post-launch) |
| `forge doctor` success rate on first run | > 90% |

### 24.2 Quality Metrics

| Metric | Target |
|---|---|
| Crash rate (% of daily sessions with crash) | < 0.5% |
| Session restore success rate after restart | > 99% |
| PTY latency p99 | < 10ms |
| User-reported data loss incidents | 0 |

### 24.3 User Satisfaction

| Metric | Target |
|---|---|
| NPS score | > 50 |
| "Account switching is seamless" (survey) | > 80% agree |
| "Session recovery worked as expected" (survey) | > 85% agree |
| Support tickets related to credential leakage | 0 |

---

## 25. MVP Scope

The MVP targets **Windows 10/11 only**, **GUI mode only**, with core workspace and session management. TUI mode is v1.0.

### 25.1 MVP Releases

FORGE MVP ships as **two simultaneous releases**:

| Release | Artifact | Target |
|---|---|---|
| **FORGE GUI** | Tauri installer (`forge-setup.exe`) | Windows 10/11 |
| **FORGE TUI + CLI** | npm packages (`@forge-agent/tui`, `@forge-agent/cli`) | Windows, macOS, Linux (any Node 18+ or bun) |

Both releases connect to the same daemon binary, which is bundled inside the GUI installer on Windows and distributed separately as `@forge-agent/daemon` on npm for TUI-only users.

### 25.2 MVP Includes (Must Have + Selected Should Have)

**Shared (GUI + TUI + CLI):**
- Workspace creation, deletion, rename
- Session launch (Claude Code and Codex CLI), stop, restart
- Account management: add/remove Anthropic and OpenAI accounts; secure OS keychain storage
- Per-session account binding and manual account switching
- Rate limit detection with notification and prompted switch
- Session persistence via daemon (sessions survive GUI/TUI close)
- Session restore on reconnect
- Scrollback buffer persistence (basic, file-based)
- Workspace env vars (stored encrypted)
- Crash-safe SQLite autosave

**GUI-specific (MVP):**
- Split-pane layout (horizontal/vertical, 2-pane minimum, resizable)
- Command palette (basic: workspace/session navigation)
- Status bar with daemon status, active session count
- Settings panel: accounts, terminal font/size, theme
- Onboarding wizard (CLI detection + first account + first workspace)
- Auto-update with rollback (Tauri Updater)

**TUI-specific (MVP):**
- Full keyboard-driven navigation (all shortcuts from Section 14.3)
- Workspace tab bar, session splits, pane focus
- Command palette (TUI version)
- `npx @forge-agent/tui` / `bunx @forge-agent/tui` zero-install experience

**CLI-specific (MVP):**
- `forge status`, `forge sessions`, `forge start/stop`, `forge switch-account`
- `forge doctor` — setup diagnostics
- `--json` flag on all commands
- Shell completions for bash, zsh, fish, PowerShell
- `npx @forge-agent/cli` / `bunx @forge-agent/cli` zero-install experience

### 25.3 MVP Excludes (Deferred)

- macOS / Linux GUI installer (v1.1)
- Cost/token tracking (v1.0)
- Git worktree integration (v1.0)
- MCP server management (v1.0)
- Workspace snapshots (v1.0)
- Session replay/recording (v2)
- Plugin system (v2)
- Docker/devcontainer isolation (v2)
- Auto-account fallback switching (v1.0)
- Agent-to-agent review flows (v2)
- Cloud sync (v2)
- Remote access (v3)
- Homebrew / winget distribution (v1.0 — post npm launch)

---

## 26. Future Scope / v2 / v3 Ideas

### v1.0 (First stable release — incremental from MVP)

- Cost and token usage tracking
- Git worktree integration per session
- MCP server management per workspace
- Workspace snapshots (git-based and file-based)
- Auto-account fallback switching (configurable priority list per provider)
- Process monitor panel (CPU/memory per session)
- Session cloning
- Layout presets (Side-by-Side, Quad, Focus+Sidebar)
- Session activity timeline
- Global search across logs and session names
- Session tags — freeform labels for cross-workspace search and filtering
- `forge init` — scaffold a `forge.workspace.json` from CLI
- winget manifest (Windows) and Homebrew tap (macOS)
- `FORGE_HOME` env var support in all three delivery modes

### v1.1

- macOS support
- Workspace export/import
- Session templates
- Workspace templates
- Session recording / replay (asciinema-compatible)
- Docker devcontainer support (opt-in, per-session)
- Notification hooks

### v1.2

- Ubuntu/Linux support
- Plugin API (read-only)
- Local LLM provider support (Ollama, LM Studio)
- Workspace template gallery (community-contributed)
- Agent-to-agent review flows (launch two sessions with shared file view)

### v2.0

- Full plugin/extension ecosystem
- Cloud sync of workspace configs (not credentials)
- Team workspaces (shared config, individual credentials)
- Web dashboard for remote monitoring (read-only)
- AI-powered session summarization ("What did Agent 1 do in the last hour?")
- Auto-resume: attempt to reconstruct agent context from scrollback on restart

### v3.0

- Multi-user shared workspaces with RBAC
- Remote FORGE server (run daemon on a remote machine, connect via secure WebSocket)
- Hosted workspace storage
- Enterprise SSO integration

---

## 27. Recommended Tech Stack

### 27.1 Decision Summary

| Layer | Choice | Runner-Up | Decision Rationale |
|---|---|---|---|
| Desktop framework | **Tauri v2** | Electron | Tauri: smaller bundle (<30MB vs 150MB+), native Rust backend, better Windows ConPTY integration, lower memory baseline. Tradeoff: Rust learning curve vs Node.js familiarity. |
| Frontend (GUI) | **React 19 + TypeScript** | Vue 3, Svelte | React: largest ecosystem, best xterm.js integration, team familiarity expectation |
| Frontend build | **Vite** | Webpack | Vite: fastest HMR, excellent TS support |
| Terminal rendering | **xterm.js** | Terminal.gui (TUI only) | xterm.js: industry standard, full xterm-256color, mouse, wide character support |
| PTY management | **portable-pty** (Rust crate) | node-pty | Rust-native, handles Windows ConPTY + POSIX, integrates with Tauri daemon |
| State management (FE) | **Zustand** | Redux Toolkit, Jotai | Zustand: minimal boilerplate, excellent TypeScript inference |
| Daemon language | **Rust** | Node.js, Go | Rust: zero-cost abstractions, no GC pauses (critical for terminal latency), excellent PTY/process crates |
| Local database | **SQLite via sqlx** (async Rust) | better-sqlite3, sled | SQLite: battle-tested, WAL mode, available everywhere |
| Credential storage | **keyring** (Rust crate) | custom DPAPI wrapper | keyring: cross-platform OS keychain abstraction (Windows/macOS/Linux) |
| IPC (GUI ↔ Daemon) | **Tauri IPC + custom named pipe** | gRPC, WebSocket | Named pipe: secure, single-user, no network exposure; Tauri IPC for GUI-to-Rust |
| TUI framework | **Ratatui** (Rust) | Ink (Node.js), Bubbletea (Go) | Ratatui: Rust-native, shares daemon code, excellent layout system |
| Packaging (GUI — Windows) | **NSIS / WiX via Tauri bundler** | Inno Setup | Tauri bundler handles this; NSIS for simplicity, WiX for enterprise signing |
| Packaging (GUI — macOS) | **DMG via Tauri bundler** | pkg | Notarized `.app` bundle inside `.dmg` |
| Packaging (GUI — Linux) | **AppImage via Tauri bundler** | Flatpak, deb | Universal, no install required; `.deb` as secondary |
| Packaging (TUI + CLI — all platforms) | **npm + bun (platform-specific binary packages)** | Cargo install, direct binary download | `npx @forge-agent/tui` / `bunx @forge-agent/tui`; follows the Biome / Turbo pattern |
| Winget (Windows) | **winget manifest** | Chocolatey | `winget install forge-agent`; first-party Windows discovery |
| Homebrew (macOS) | **Custom tap** | MacPorts | `brew install forge-agent/tap/forge`; standard macOS install path |
| Auto-update | **Tauri Updater plugin** | Squirrel, custom | Tauri Updater: built-in, Ed25519 signature verification |
| Error reporting | **Sentry (Rust + JS SDKs)** | Rollbar, custom | Sentry: cross-stack, privacy-safe configuration available |

### 27.2 Architecture Overview

```
┌────────────────────────────────────────────┐
│             FORGE Application               │
│                                            │
│  ┌────────────────────────────────────┐   │
│  │     Tauri Shell (Rust)             │   │
│  │  ┌─────────────────────────────┐  │   │
│  │  │   React Frontend (TS/Vite)  │  │   │
│  │  │   xterm.js terminal panes   │  │   │
│  │  │   Zustand state             │  │   │
│  │  └──────────────┬──────────────┘  │   │
│  │                 │ Tauri IPC       │   │
│  │  ┌──────────────▼──────────────┐  │   │
│  │  │   Tauri Commands (Rust)     │  │   │
│  │  └──────────────┬──────────────┘  │   │
│  └─────────────────┼─────────────────┘   │
│                    │ Named Pipe / Unix Sock │
│  ┌─────────────────▼─────────────────────┐ │
│  │         FORGE Daemon (Rust)           │ │
│  │                                       │ │
│  │  ┌──────────────────────────────┐    │ │
│  │  │  PTY Manager (portable-pty)  │    │ │
│  │  └──────────────────────────────┘    │ │
│  │  ┌──────────────────────────────┐    │ │
│  │  │  Session Manager             │    │ │
│  │  └──────────────────────────────┘    │ │
│  │  ┌──────────────────────────────┐    │ │
│  │  │  Workspace Manager           │    │ │
│  │  └──────────────────────────────┘    │ │
│  │  ┌──────────────────────────────┐    │ │
│  │  │  Credential Manager (keyring)│    │ │
│  │  └──────────────────────────────┘    │ │
│  │  ┌──────────────────────────────┐    │ │
│  │  │  SQLite (sqlx)               │    │ │
│  │  └──────────────────────────────┘    │ │
│  └───────────────────────────────────────┘ │
└────────────────────────────────────────────┘

External processes:
  claude (Claude Code CLI)
  codex (Codex CLI)
  custom-agent-binary
  mcp-server-process(es)
```

### 27.3 Tradeoffs Acknowledged

**Tauri vs Electron:** Tauri requires Rust knowledge. The daemon is already in Rust, so the Tauri backend is a natural fit. The frontend remains TypeScript/React. Electron would be more approachable for a JS-only team but would result in higher memory usage (200MB+ baseline vs <50MB for Tauri), a larger installer, and more complex PTY integration.

**Rust daemon vs Node.js daemon:** A Rust daemon has no GC, which is critical for terminal latency. A Node.js daemon would be simpler to write but risks GC pauses causing PTY input lag. For a product where sub-10ms latency is a core requirement, Rust is correct.

**Ratatui (TUI) vs Ink (Node.js):** Ratatui shares the Rust runtime with the daemon. Ink would require a separate Node.js process for TUI mode, adding ~30MB memory and a process boundary. Ratatui is the clear choice given the Rust-first daemon.

### 27.4 npm / bun Distribution Architecture

FORGE TUI and CLI are distributed as npm packages using the **platform-specific binary package pattern** (identical to how Biome, Turbo, and `@tailwindcss/oxide` are distributed).

**Package structure:**

```
@forge-agent/tui                    # Root package — installs correct platform binary
@forge-agent/tui-win32-x64          # Windows x64 binary
@forge-agent/tui-win32-arm64        # Windows ARM64
@forge-agent/tui-darwin-x64         # macOS Intel
@forge-agent/tui-darwin-arm64       # macOS Apple Silicon
@forge-agent/tui-linux-x64-musl     # Linux x64 (Alpine / musl)
@forge-agent/tui-linux-x64-gnu      # Linux x64 (Debian / glibc)
@forge-agent/tui-linux-arm64-gnu    # Linux ARM64

@forge-agent/cli                    # Root package — same pattern
@forge-agent/cli-win32-x64
... (same platform matrix)
```

**Root package `@forge-agent/tui/package.json` pattern:**

```json
{
  "name": "@forge-agent/tui",
  "version": "1.0.0",
  "bin": { "forge-tui": "./bin/forge-tui" },
  "optionalDependencies": {
    "@forge-agent/tui-win32-x64": "1.0.0",
    "@forge-agent/tui-darwin-arm64": "1.0.0",
    "@forge-agent/tui-linux-x64-gnu": "1.0.0"
  },
  "scripts": {
    "postinstall": "node install.js"
  }
}
```

`install.js` detects `process.platform` + `process.arch`, copies the matching binary from the correct optional dependency to `./bin/forge-tui`, and marks it executable.

**Usage after npm install:**

```bash
# Global install
npm install -g @forge-agent/tui @forge-agent/cli
forge-tui
forge status

# One-shot with npx / bunx (no install required)
npx @forge-agent/tui
bunx @forge-agent/tui

# bun global
bun add -g @forge-agent/tui
```

**CI pipeline for releases:**

1. GitHub Actions matrix builds the Rust TUI and CLI binaries for all 8 platform targets using `cross-rs`
2. Each binary is packaged into its platform-specific npm package and published to npm registry
3. Root packages are published last (after all platform packages are live)
4. Tauri GUI installers are uploaded to GitHub Releases and the Tauri update server
5. winget manifest PR is auto-submitted via `winget-releaser` Action
6. Homebrew formula PR is auto-submitted via `homebrew-releaser` Action

**Version pinning:**

TUI, CLI, and daemon are always released together with matching semver. The npm packages declare a peer dependency on the same daemon version. Running an old CLI against a newer daemon (or vice versa) shows a clear version mismatch error.

---

## 28. Assumptions

- **A1:** Claude Code and Codex CLI are installable on the target machine by the user before FORGE is used. FORGE detects but does not install these CLIs.
- **A2:** API keys for Anthropic and OpenAI are obtained by the user independently. FORGE manages but does not provision accounts.
- **A3:** The host machine runs Windows 10 1903+ for ConPTY support. Older Windows versions are not supported in MVP.
- **A4:** Users have at least 4GB RAM available. Memory budget for 16 sessions (~1.5GB) assumes this is not the machine's total RAM.
- **A5:** Single-user per machine model for MVP. Multi-user Windows installations (multiple user accounts) are not in scope.
- **A6:** Agent CLIs communicate with their APIs over the internet. FORGE does not proxy these requests.
- **A7:** The operating system's keychain is available and accessible. Headless/CI environments are not a supported use case in MVP.
- **A8:** Users agree to FORGE's privacy policy which states terminal content is stored locally only.

---

## 29. Dependencies

| Dependency | Type | Risk | Notes |
|---|---|---|---|
| Claude Code CLI | External binary | Medium | Interface may change; use provider adapter pattern |
| Codex CLI (OpenAI) | External binary | Medium | Same as above |
| Tauri v2 | Framework | Low | Actively maintained; Apache 2.0 license |
| portable-pty | Rust crate | Low | Well-maintained; ConPTY support verified |
| xterm.js | JS library | Low | Industry standard; MIT license |
| sqlx | Rust crate | Low | Production-grade async SQLite in Rust |
| keyring (Rust) | Rust crate | Low | Cross-platform, well-tested |
| Ratatui | Rust crate | Low | Actively maintained; MIT license |
| Windows ConPTY | OS API | Low | Available since Windows 10 1903 |
| Windows Credential Store | OS API | Low | Stable; available since Windows Vista |
| npm registry | Distribution | Low | For publishing `@forge-agent/*` packages |
| bun | Distribution | Low | Tested as alternative runtime for TUI/CLI packages |
| cross-rs | Build tool | Low | Cross-compilation for platform-specific npm binaries |
| GitHub Actions | CI/CD | Low | Matrix builds + automated winget/brew release PRs |

---

## 30. Acceptance Criteria

### 30.1 Core Session and Workspace

- [ ] A user can create a workspace with a name and root directory in < 30 seconds.
- [ ] A user can launch a Claude Code session in a workspace and type commands into it.
- [ ] A user can launch a Codex CLI session in the same workspace, simultaneously, in a separate pane.
- [ ] The two sessions do not interfere with each other's PTY input/output.
- [ ] Closing the FORGE window does not kill either session (daemon keeps them alive).
- [ ] Reopening FORGE reconnects both sessions and shows their scrollback history.

### 30.2 Account Management

- [ ] A user can add two Anthropic accounts with different labels.
- [ ] Adding an account stores the API key in the OS keychain; the key is never visible in any log file.
- [ ] A user can switch the account on a running session and the session restarts using the new key within 3 seconds.

### 30.3 Rate Limit Detection

- [ ] When Claude Code outputs a `rate_limit_error` pattern in its PTY, the session status changes to `RATE_LIMITED` within 2 seconds.
- [ ] A notification appears prompting account switch.
- [ ] The user can dismiss the notification without switching.

### 30.4 Reliability

- [ ] Crash-killing the GUI process (task manager) leaves the daemon running and sessions active.
- [ ] Restarting the GUI reconnects to the daemon and all sessions are shown.
- [ ] Starting the app after an unexpected OS shutdown shows all sessions in STOPPED status with their configs intact; user can relaunch any session with one click.

### 30.5 Security

- [ ] No API key appears in any log file under `%APPDATA%\FORGE\logs\`.
- [ ] Workspace export does not include credential values.
- [ ] The named pipe for GUI-daemon IPC is not accessible to other user accounts on the same machine.

### 30.6 Performance

- [ ] App launches to workspace dashboard in < 2 seconds on a machine with Intel Core i5 (8th gen) or equivalent.
- [ ] 4 simultaneous active sessions show no perceptible PTY input lag.

### 30.7 npm / bun Distribution

- [ ] `npx @forge-agent/tui` on a machine with Node 18+ launches the TUI and connects to a running daemon within 5 seconds on first run (binary download time excluded).
- [ ] `bunx @forge-agent/tui` works identically on a machine with bun installed.
- [ ] `npx @forge-agent/cli forge doctor` reports all detected CLIs, keychain status, and daemon health without errors on a correctly configured machine.
- [ ] `npm install -g @forge-agent/cli && forge status` works on Windows, macOS, and Linux without additional configuration.
- [ ] Platform-specific binary packages install only the binary matching `process.platform + process.arch`; no cross-platform binaries are downloaded.
- [ ] `forge --version` and `forge-tui --version` match the published npm package version exactly.

### 30.8 FORGE CLI Commands

- [ ] `forge sessions --json` outputs valid parseable JSON with session IDs, statuses, and workspace names.
- [ ] `forge stop <session-id>` terminates the target session within 3 seconds.
- [ ] `forge doctor` exits with code 0 on a healthy setup; exits with code 1 and a human-readable error list on a broken setup.
- [ ] Shell completions work after running `forge completions bash >> ~/.bashrc` on Linux and `forge completions zsh >> ~/.zshrc` on macOS.

---

## Distribution Channels Summary

| Channel | Artifact | Platform | Timeline |
|---|---|---|---|
| Tauri GUI installer (`.exe`) | `forge-setup-x.y.z.exe` | Windows 10/11 | MVP |
| npm — `@forge-agent/tui` | Binary npm package | Win/macOS/Linux | MVP |
| npm — `@forge-agent/cli` | Binary npm package | Win/macOS/Linux | MVP |
| bun — `@forge-agent/tui` | Same package, bun runtime | Win/macOS/Linux | MVP |
| GitHub Releases | All artifacts, checksums | All | MVP |
| Tauri GUI installer (`.dmg`) | `forge-x.y.z.dmg` | macOS 12+ | v1.1 |
| Tauri GUI installer (`.AppImage`) | `forge-x.y.z.AppImage` | Ubuntu 22.04+ | v1.2 |
| winget | `winget install forge-agent` | Windows | v1.0 |
| Homebrew tap | `brew install forge-agent/tap/forge` | macOS | v1.0 |
| Flatpak / apt PPA | `.flatpak` / `.deb` | Linux | v1.2 |

**Install examples across runtimes:**

```bash
# No install — just run (Node.js or bun must exist)
npx @forge-agent/tui
bunx @forge-agent/tui

# Global install
npm i -g @forge-agent/cli @forge-agent/tui
bun add -g @forge-agent/cli @forge-agent/tui

# Windows (GUI)
winget install forge-agent         # v1.0
# or download setup.exe from GitHub Releases

# macOS (GUI)
brew install --cask forge-agent    # v1.1

# macOS/Linux (TUI only, no GUI)
npm i -g @forge-agent/tui
```

---

*End of FORGE PRD v1.1.0-draft*
