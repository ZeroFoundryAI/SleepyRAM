//! Check that unsupported servers and stateful options fail closed in the built EXE.
use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::windows::process::CommandExt,
    process::{Command, Stdio},
};

const EXE: &str = env!("CARGO_BIN_EXE_SleepyRAM");

fn pool() -> Command {
    let mut cmd = Command::new(EXE);
    cmd.creation_flags(0x08000000).args([
        "worker-pool",
        "--workers",
        "2",
        "--tools",
        "capacity_snapshot",
    ]);
    cmd
}

#[test]
fn rejects_stateful_or_ambiguous_options() {
    for extra in [
        &["--stateful"][..],
        &["--tools", "other"],
        &["--scope", "other"],
        &["--workers", "9"],
    ] {
        let out = pool()
            .args(extra)
            .args(["--", EXE, "mcp"])
            .output()
            .unwrap();
        assert!(!out.status.success());
    }
}

#[test]
fn a_matching_name_cannot_enroll_the_resource_server() {
    // The built-in server also has stateful tools. It makes no pool declaration.
    let dir = std::env::temp_dir().join(format!("sleepyram-pool-test-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let mut child = pool()
        .args(["--timeout", "5", "--", EXE, "mcp"])
        .env("SLEEPY_RAM_HOME", &dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut input = child.stdin.take().unwrap();
    for (id, method, params) in [
        (
            1,
            "initialize",
            json!({"protocolVersion":"2025-11-25","clientInfo":{"name":"test","version":"1"},"capabilities":{}}),
        ),
        (
            2,
            "tools/call",
            json!({"name":"capacity_snapshot","arguments":{}}),
        ),
    ] {
        writeln!(
            input,
            "{}",
            json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
        )
        .unwrap();
        let mut line = String::new();
        out.read_line(&mut line).unwrap();
        let reply: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(reply["id"], id);
        assert!(reply["error"].is_object());
    }
    drop(input);
    assert!(child.wait().unwrap().success());
    for child in ["gateways", "orders"] {
        let _ = fs::remove_dir(dir.join(child));
    }
    fs::remove_dir(dir).unwrap();
}
