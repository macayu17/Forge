//! Unix-only end-to-end smoke test for the FORGE IPC transport.
//!
//! `ipc_smoke.rs` is now cross-platform and covers the request
//! surface against a real daemon subprocess on every OS. This file
//! adds Unix-only coverage that is specifically interesting on POSIX:
//! the Unix-domain-socket transport itself (the `cfg(unix)` branch of
//! `IpcListener`), the in-process listener accept path, and the
//! behavior of two clients opening concurrent connections against
//! the same socket. On Windows the named-pipe transport is exercised
//! by the same `ipc_smoke.rs` and `e2e.rs`.
//!
//! The assertions are deliberately narrow: they verify that a
//! daemon subprocess bound to a Unix socket is reachable, responds
//! to `GuiAttach`, and serves `ListWorkspaces` with an empty
//! collection on a fresh data dir.

#![cfg(unix)]

use forge_shared::ipc::{IpcRequest, IpcResponse};

mod common;

#[tokio::test]
async fn unix_socket_end_to_end_round_trip() {
    let addr = common::unique_addr();
    let handle = common::DaemonHandle::spawn(&addr);
    common::wait_for_addr(&addr).await;

    // GuiAttach: the first thing a real client sends.
    let resp = common::call(&addr, IpcRequest::GuiAttach).await;
    assert!(
        matches!(resp, IpcResponse::Success),
        "GuiAttach should succeed, got {:?}",
        resp
    );

    // ListWorkspaces: a fresh data dir has zero workspaces.
    let resp = common::call(&addr, IpcRequest::ListWorkspaces).await;
    match resp {
        IpcResponse::Workspaces(ws) => {
            assert!(ws.is_empty(), "fresh data dir should have no workspaces")
        }
        other => panic!("ListWorkspaces returned wrong variant: {:?}", other),
    }

    // Second GuiAttach in a row should also succeed; the daemon does
    // not maintain per-client state for the attach handshake, so this
    // exercises the idempotency of the listener loop.
    let resp = common::call(&addr, IpcRequest::GuiAttach).await;
    assert!(matches!(resp, IpcResponse::Success));

    // Detach on exit (best-effort; the daemon does not require this).
    let resp = common::call(&addr, IpcRequest::GuiDetach).await;
    assert!(matches!(resp, IpcResponse::Success));

    // The Drop impl on `DaemonHandle` kills the child and removes
    // the socket file; nothing else to clean up.
    drop(handle);
}

#[tokio::test]
async fn unix_socket_simultaneous_clients_get_independent_streams() {
    // Two clients connecting to the same daemon simultaneously. The
    // Unix listener must hand each one its own stream; this verifies
    // the per-connection `IpcStream` is genuinely independent.
    let addr = common::unique_addr();
    let handle = common::DaemonHandle::spawn(&addr);
    common::wait_for_addr(&addr).await;

    let addr1 = addr.clone();
    let addr2 = addr.clone();
    let t1 = tokio::spawn(async move {
        let r = common::call(&addr1, IpcRequest::GuiAttach).await;
        assert!(matches!(r, IpcResponse::Success));
    });
    let t2 = tokio::spawn(async move {
        let r = common::call(&addr2, IpcRequest::GuiAttach).await;
        assert!(matches!(r, IpcResponse::Success));
    });
    let (a, b) = tokio::join!(t1, t2);
    a.expect("client 1 join");
    b.expect("client 2 join");

    drop(handle);
}
