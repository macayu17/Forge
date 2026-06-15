//! Phase 1.11: spawn a real shell via portable-pty directly, write to it,
//! read output. These tests do not use the long-lived PtyManager so that the
//! test process can exit cleanly after each test (the manager's reader task
//! runs in tokio::task::spawn_blocking, which can keep a test process alive
//! after the test function returns).
//!
//! The e2e tests in this directory exercise the full daemon flow over IPC,
//! including the manager's lifecycle.

use portable_pty::{native_pty_system, CommandBuilder, PtySize as PortablePtySize};
use std::io::{Read, Write};
use std::time::{Duration, Instant};

#[test]
fn spawns_cmd_writes_and_reads_output() {
    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PortablePtySize {
            rows: 40,
            cols: 120,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("openpty");

    let mut cmd = CommandBuilder::new("cmd.exe");
    cmd.arg("/C");
    cmd.arg("echo FORGE_PTY_OK");
    cmd.env("TERM", "xterm-256color");

    let _child = pair.slave.spawn_command(cmd).expect("spawn");
    drop(pair.slave);

    let mut reader = pair.master.try_clone_reader().expect("reader");
    let mut writer = pair.master.take_writer().expect("writer");

    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 4096];
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if String::from_utf8_lossy(&buf).contains("FORGE_PTY_OK") {
                    break;
                }
            }
            Err(_) => break,
        }
    }

    assert!(
        String::from_utf8_lossy(&buf).contains("FORGE_PTY_OK"),
        "expected marker in output, got: {:?}",
        String::from_utf8_lossy(&buf)
    );

    // Touch the writer to verify it is a live handle.
    let _ = writer.write_all(b"\r\n");
    let _ = writer.flush();
}

#[test]
fn writes_to_stdin_appear_in_output() {
    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PortablePtySize {
            rows: 40,
            cols: 120,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("openpty");

    let mut cmd = CommandBuilder::new("cmd.exe");
    cmd.arg("/Q");
    cmd.arg("/K");
    cmd.arg("prompt $G");
    cmd.env("TERM", "xterm-256color");

    let mut child = pair.slave.spawn_command(cmd).expect("spawn");
    drop(pair.slave);

    let mut reader = pair.master.try_clone_reader().expect("reader");
    let mut writer = pair.master.take_writer().expect("writer");

    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 4096];
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if String::from_utf8_lossy(&buf).contains(">") {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    assert!(
        String::from_utf8_lossy(&buf).contains(">"),
        "did not see prompt; got: {:?}",
        String::from_utf8_lossy(&buf)
    );
    buf.clear();

    writer.write_all(b"echo FORGE_WRITE_OK\r\n").expect("write");
    writer.flush().expect("flush");

    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if String::from_utf8_lossy(&buf).contains("FORGE_WRITE_OK") {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    assert!(
        String::from_utf8_lossy(&buf).contains("FORGE_WRITE_OK"),
        "did not see echo output; got: {:?}",
        String::from_utf8_lossy(&buf)
    );

    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn kill_terminates_pty() {
    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PortablePtySize {
            rows: 40,
            cols: 120,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("openpty");

    let mut cmd = CommandBuilder::new("cmd.exe");
    cmd.arg("/Q");
    cmd.arg("/K");
    cmd.arg("prompt $G");
    cmd.env("TERM", "xterm-256color");

    let mut child = pair.slave.spawn_command(cmd).expect("spawn");
    drop(pair.slave);

    let pid = child.process_id();
    assert!(pid.is_some(), "child should have a pid");

    let _status = child.kill().expect("kill");
    let _ = child.wait();
}

#[test]
fn multiple_ptys_are_independent() {
    let pty_system = native_pty_system();
    let mut children = Vec::new();

    for letter in [b'A', b'B'] {
        let pair = pty_system
            .openpty(PortablePtySize {
                rows: 40,
                cols: 120,
                pixel_width: 0,
                pixel_height: 0,
            })
            .expect("openpty");

        let mut cmd = CommandBuilder::new("cmd.exe");
        cmd.arg("/C");
        let arg = format!("echo {}", letter as char);
        cmd.arg(arg);
        cmd.env("TERM", "xterm-256color");

        let child = pair.slave.spawn_command(cmd).expect("spawn");
        drop(pair.slave);
        children.push(child);

        let mut reader = pair.master.try_clone_reader().expect("reader");
        let mut buf: Vec<u8> = Vec::new();
        let mut chunk = [0u8; 4096];
        let start = Instant::now();
        let expected = (letter as char).to_string();
        while start.elapsed() < Duration::from_secs(5) {
            match reader.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    buf.extend_from_slice(&chunk[..n]);
                    if String::from_utf8_lossy(&buf).contains(&expected) {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        assert!(
            String::from_utf8_lossy(&buf).contains(&expected),
            "expected {} in output, got: {:?}",
            expected,
            String::from_utf8_lossy(&buf)
        );
    }

    for mut child in children {
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[test]
fn resize_does_not_panic() {
    let pty_system = native_pty_system();
    let pair = pty_system
        .openpty(PortablePtySize {
            rows: 40,
            cols: 120,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("openpty");

    let mut cmd = CommandBuilder::new("cmd.exe");
    cmd.arg("/Q");
    cmd.arg("/K");
    cmd.arg("prompt $G");
    cmd.env("TERM", "xterm-256color");

    let mut child = pair.slave.spawn_command(cmd).expect("spawn");
    drop(pair.slave);

    pair.master
        .resize(PortablePtySize {
            rows: 50,
            cols: 200,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("resize");

    let size = pair.master.get_size().expect("get_size");
    assert_eq!(size.rows, 50);
    assert_eq!(size.cols, 200);

    let _ = child.kill();
    let _ = child.wait();
}
