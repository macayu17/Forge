/**
 * Mirrored IPC event types for the frontend.
 * Keep in sync with crates/forge-shared/src/ipc/mod.rs.
 */
import type { SessionStatus, Uuid } from './index';

export interface PtyOutputEvent {
  type: 'PtyOutput';
  payload: { pty_id: string; data: number[] };
}

export interface SessionStatusChangedEvent {
  type: 'SessionStatusChanged';
  payload: { session_id: Uuid; status: SessionStatus };
}

export interface RateLimitDetectedEvent {
  type: 'RateLimitDetected';
  payload: { session_id: Uuid; matched_pattern: string };
}

export interface AccountAutoSwitchedEvent {
  type: 'AccountAutoSwitched';
  payload: { session_id: Uuid; to_account: Uuid; to_label: string };
}

export interface TokenUsageUpdatedEvent {
  type: 'TokenUsageUpdated';
  payload: { session_id: Uuid; label: string; count: number };
}

export interface SessionStoppedEvent {
  type: 'SessionStopped';
  payload: { session_id: Uuid; exit_code: number | null };
}

export interface WorkspaceUpdatedEvent {
  type: 'WorkspaceUpdated';
  payload: { workspace_id: Uuid };
}

export interface HealthReport {
  status: 'Healthy' | 'Degraded' | 'Unhealthy';
  last_tick_at_ms: number;
  warnings: number;
  errors: number;
}

export interface DaemonHealthEvent {
  type: 'DaemonHealth';
  payload: HealthReport;
}

export interface ResourceSnapshotTakenEvent {
  type: 'ResourceSnapshotTaken';
  payload: {
    session_id: Uuid;
    timestamp: string;
    cpu_percent: number;
    memory_bytes: number;
  };
}

export type IpcEvent =
  | PtyOutputEvent
  | SessionStatusChangedEvent
  | RateLimitDetectedEvent
  | AccountAutoSwitchedEvent
  | TokenUsageUpdatedEvent
  | SessionStoppedEvent
  | WorkspaceUpdatedEvent
  | DaemonHealthEvent
  | ResourceSnapshotTakenEvent;
