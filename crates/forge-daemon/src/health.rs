//! Daemon health monitoring.
//!
//! Owns the counters and the periodic-tick task that drives the
//! `IpcEvent::DaemonHealth` broadcast. Health status is computed
//! from the recent log activity:
//!
//! * No recorded warnings or errors   => `Healthy`
//! * Only warnings (recoverable I/O)  => `Degraded`
//! * Any recorded error (failed IPC,
//!   crashed session, etc.)           => `Unhealthy`
//!
//! The status is a snapshot — it can transition Healthy -> Degraded
//! -> Unhealthy over the daemon's lifetime, but it does not
//! auto-recover: the counters are cumulative. A future enhancement
//! could track a rolling window, but for the current status-bar
//! use case a single cumulative counter is the simpler and more
//! honest signal.

use chrono::Utc;
use forge_shared::ipc::{DaemonHealthStatus, HealthReport};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::sync::broadcast;

#[derive(Debug, Default)]
struct HealthCounters {
    warnings: AtomicU64,
    errors: AtomicU64,
}

impl HealthCounters {
    fn snapshot_status(&self) -> DaemonHealthStatus {
        if self.errors.load(Ordering::Relaxed) > 0 {
            DaemonHealthStatus::Unhealthy
        } else if self.warnings.load(Ordering::Relaxed) > 0 {
            DaemonHealthStatus::Degraded
        } else {
            DaemonHealthStatus::Healthy
        }
    }

    fn snapshot_report(&self) -> HealthReport {
        HealthReport {
            status: self.snapshot_status(),
            last_tick_at_ms: Utc::now().timestamp_millis(),
            warnings: self.warnings.load(Ordering::Relaxed),
            errors: self.errors.load(Ordering::Relaxed),
        }
    }
}

/// Shared, thread-safe health state. Cloned cheaply; counters are
/// atomic so the daemon can record warnings/errors from any task.
#[derive(Clone, Debug, Default)]
pub struct HealthMonitor {
    counters: Arc<HealthCounters>,
}

impl HealthMonitor {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record a recoverable warning (e.g. scrollback flush failure).
    pub fn record_warning(&self) {
        self.counters.warnings.fetch_add(1, Ordering::Relaxed);
    }

    /// Record a non-recoverable error (e.g. session that could not
    /// be started, IPC parse failure). The status will read
    /// `Unhealthy` for the rest of the daemon lifetime.
    pub fn record_error(&self) {
        self.counters.errors.fetch_add(1, Ordering::Relaxed);
    }

    /// Take a current snapshot without mutating any state.
    pub fn report(&self) -> HealthReport {
        self.counters.snapshot_report()
    }

    /// Spawn a background task that emits `IpcEvent::DaemonHealth`
    /// every `interval` seconds. Returns immediately; the task
    /// lives until the broadcast channel is closed (which never
    /// happens in a healthy daemon).
    pub fn spawn_emitter(
        &self,
        event_tx: broadcast::Sender<forge_shared::ipc::IpcEvent>,
        interval: std::time::Duration,
    ) -> tokio::task::JoinHandle<()> {
        let monitor = self.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(interval);
            // Skip the immediate first tick so the GUI status bar
            // does not see a tick that was actually generated before
            // it had a chance to subscribe.
            tick.tick().await;
            loop {
                tick.tick().await;
                let report = monitor.report();
                // Best-effort broadcast: if there are no subscribers
                // the send returns an error which we silently ignore.
                let _ = event_tx.send(forge_shared::ipc::IpcEvent::DaemonHealth(report));
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_monitor_reports_healthy() {
        let m = HealthMonitor::new();
        let r = m.report();
        assert_eq!(r.status, DaemonHealthStatus::Healthy);
        assert_eq!(r.warnings, 0);
        assert_eq!(r.errors, 0);
        assert!(r.last_tick_at_ms > 0);
    }

    #[test]
    fn recording_a_warning_downgrades_to_degraded() {
        let m = HealthMonitor::new();
        m.record_warning();
        let r = m.report();
        assert_eq!(r.status, DaemonHealthStatus::Degraded);
        assert_eq!(r.warnings, 1);
        assert_eq!(r.errors, 0);
    }

    #[test]
    fn recording_an_error_downgrades_to_unhealthy() {
        let m = HealthMonitor::new();
        m.record_error();
        let r = m.report();
        assert_eq!(r.status, DaemonHealthStatus::Unhealthy);
        assert_eq!(r.warnings, 0);
        assert_eq!(r.errors, 1);
    }

    #[test]
    fn errors_outrank_warnings() {
        // Even with no warnings, an error is Unhealthy.
        let m = HealthMonitor::new();
        m.record_warning();
        m.record_error();
        assert_eq!(m.report().status, DaemonHealthStatus::Unhealthy);
    }

    #[test]
    fn multiple_warnings_accumulate() {
        let m = HealthMonitor::new();
        for _ in 0..5 {
            m.record_warning();
        }
        assert_eq!(m.report().warnings, 5);
        assert_eq!(m.report().status, DaemonHealthStatus::Degraded);
    }

    #[test]
    fn multiple_errors_accumulate() {
        let m = HealthMonitor::new();
        for _ in 0..3 {
            m.record_error();
        }
        assert_eq!(m.report().errors, 3);
        assert_eq!(m.report().status, DaemonHealthStatus::Unhealthy);
    }

    #[test]
    fn counter_shares_state_across_clones() {
        // HealthMonitor is Clone; clones must share the same counters.
        let m1 = HealthMonitor::new();
        let m2 = m1.clone();
        m1.record_warning();
        m2.record_error();
        let r = m1.report();
        assert_eq!(r.warnings, 1);
        assert_eq!(r.errors, 1);
    }

    #[test]
    fn snapshot_includes_a_recent_timestamp() {
        // A report generated "now" should have a timestamp within a
        // few seconds of the current wall clock. This is a smoke
        // test for the timestamp field; the exact value drifts.
        let before = Utc::now().timestamp_millis();
        let m = HealthMonitor::new();
        let r = m.report();
        let after = Utc::now().timestamp_millis();
        assert!(r.last_tick_at_ms >= before);
        assert!(r.last_tick_at_ms <= after);
    }
}
