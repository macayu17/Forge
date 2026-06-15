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

export interface DaemonHealthEvent {
  type: 'DaemonHealth';
  payload: { status: 'ok' | 'degraded' | 'unhealthy' };
}

export type IpcEvent =
  | PtyOutputEvent
  | SessionStatusChangedEvent
  | RateLimitDetectedEvent
  | TokenUsageUpdatedEvent
  | SessionStoppedEvent
  | WorkspaceUpdatedEvent
  | DaemonHealthEvent;
