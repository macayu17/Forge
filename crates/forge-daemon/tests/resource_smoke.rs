//! Integration test for the resource-monitor round trip.
//!
//! Phase 6 wired `ResourceMonitor` into the daemon via a periodic
//! task in `main.rs` that polls every running session every 10s and
//! records CPU/memory into a per-session ring buffer. This test
//! exercises the IpcRequest::ListResourceSnapshots path so we know
//! the daemon does not crash on the call and that an unknown
//! session returns an empty list (no recorded samples).

use forge_shared::ipc::{IpcRequest, IpcResponse};
use std::time::Duration;
use tokio::time::sleep;
use uuid::Uuid;

#[path = "common/mod.rs"]
mod common;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn list_resource_snapshots_for_unknown_session_is_empty() {
    let pipe = common::unique_pipe_name();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_pipe(&pipe).await;
    sleep(Duration::from_millis(400)).await;

    // A session id the daemon has never heard of. The endpoint must
    // not crash; it returns an empty vec.
    let bogus = Uuid::new_v4();
    let resp = common::call(
        &pipe,
        IpcRequest::ListResourceSnapshots { session_id: bogus },
    )
    .await;
    match resp {
        IpcResponse::ResourceSnapshots(snaps) => {
            assert!(
                snaps.is_empty(),
                "expected no samples for unknown session, got {}",
                snaps.len()
            );
        }
        other => panic!("ListResourceSnapshots: unexpected response: {:?}", other),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn list_resource_snapshots_round_trip_under_load() {
    // Stress: call the endpoint many times in quick succession. The
    // daemon must not deadlock, must not return anything but a
    // ResourceSnapshots variant, and the session id field must
    // round-trip (we never read the per-sample ids in this test,
    // but the response must still be well-formed).
    let pipe = common::unique_pipe_name();
    let _daemon = common::DaemonHandle::spawn(&pipe);
    common::wait_for_pipe(&pipe).await;
    sleep(Duration::from_millis(400)).await;

    let session_id = Uuid::new_v4();
    for _ in 0..20 {
        let resp = common::call(&pipe, IpcRequest::ListResourceSnapshots { session_id }).await;
        match resp {
            IpcResponse::ResourceSnapshots(_) => {}
            other => panic!("ListResourceSnapshots: unexpected response: {:?}", other),
        }
    }
}
