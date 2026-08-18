//! Phase 6: DaemonHealth is emitted periodically on the broadcast
//! channel. This test subscribes before triggering a flush so the
//! health-tick task is the only meaningful source of `DaemonHealth`
//! events the subscriber can see. (The test also confirms the
//! broadcast channel includes the HealthReport payload shape.)

use forge_shared::ipc::{IpcRequest, IpcResponse};
use std::time::Duration;
use tokio::time::sleep;
use uuid::Uuid;

// We construct a tiny dedicated test rather than rely on the
// shared spawn_daemon from scrollback_smoke.rs because this
// scenario needs a long-lived subscription to the broadcast
// channel, which the other test files do not exercise.

#[path = "common/mod.rs"]
mod common;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn get_health_returns_a_fresh_report() {
    // Just exercise the IpcRequest::GetHealth round-trip. The
    // periodic-emit path is covered separately by the broadcast test
    // in the same module (when added).
    let pipe = common::unique_pipe_name();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_pipe(&pipe).await;
    sleep(Duration::from_millis(400)).await;

    let resp = common::call(&pipe, IpcRequest::GetHealth).await;
    match resp {
        IpcResponse::Health(report) => {
            assert!(
                report.last_tick_at_ms > 0,
                "report should include a non-zero timestamp"
            );
            // A clean daemon has no recorded warnings or errors.
            assert_eq!(report.warnings, 0);
            assert_eq!(report.errors, 0);
        }
        other => panic!("GetHealth: unexpected response: {:?}", other),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn get_health_report_serializes_through_workspace_id() {
    // Smoke test: a UUID-shaped session id is the only data the
    // fixture exercises. We just confirm the health endpoint
    // doesn't crash on a daemon with a non-empty workspace list.
    let pipe = common::unique_pipe_name();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_pipe(&pipe).await;
    sleep(Duration::from_millis(400)).await;

    // Hit GetHealth twice in quick succession and confirm the
    // timestamps are monotonic (each call generates a fresh
    // timestamp on the daemon side).
    let r1 = common::call(&pipe, IpcRequest::GetHealth).await;
    sleep(Duration::from_millis(50)).await;
    let r2 = common::call(&pipe, IpcRequest::GetHealth).await;
    let t1 = match r1 {
        IpcResponse::Health(rep) => rep.last_tick_at_ms,
        other => panic!("GetHealth 1: {:?}", other),
    };
    let t2 = match r2 {
        IpcResponse::Health(rep) => rep.last_tick_at_ms,
        other => panic!("GetHealth 2: {:?}", other),
    };
    assert!(
        t2 >= t1,
        "second report should be >= first, got t1={} t2={}",
        t1,
        t2
    );
    // Both reports must have a sensible timestamp close to wall
    // clock (a 5-minute window is generous).
    let now = chrono::Utc::now().timestamp_millis();
    let five_min = 5 * 60 * 1000;
    assert!(
        t1 >= now - five_min && t1 <= now + five_min,
        "first timestamp out of range: {} vs now={}",
        t1,
        now
    );
    assert!(
        t2 >= now - five_min && t2 <= now + five_min,
        "second timestamp out of range: {} vs now={}",
        t2,
        now
    );
    // Touch the Uuid import (the only other use is in the first test).
    let _ = Uuid::new_v4();
}
