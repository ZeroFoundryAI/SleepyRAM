//! The request must work without credentials, a model provider or agent settings.
use serde_json::{json, Value};
use std::{
    io::Write,
    process::{Command, Stdio},
};

fn app() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_SleepyRAM"));
    c.env_clear()
        .env("PATH", "")
        .env("SLEEPYRAM_PRIVATE_TEST", "never-print-this");
    for key in ["SystemRoot", "WINDIR", "TEMP", "TMP"] {
        if let Some(v) = std::env::var_os(key) {
            c.env(key, v);
        }
    }
    c
}

fn check(text: &str) {
    assert!(!text.contains("never-print-this"));
    assert!(text.contains("Advice only"));
    let lines: Vec<_> = text.lines().collect();
    assert_eq!(lines.len(), 3);
    let job: Value = serde_json::from_str(lines[1].strip_prefix("Proposed job ").unwrap()).unwrap();
    assert_eq!(job, json!({"threads":3,"ram_mib":512,"vram_mib":0}));
    let metrics: Value =
        serde_json::from_str(lines[2].strip_prefix("Current totals ").unwrap()).unwrap();
    assert_eq!(metrics.as_object().unwrap().len(), 8);
    for (k, v) in metrics.as_object().unwrap() {
        assert!(matches!(
            k.as_str(),
            "cpu_percent"
                | "cpu_slots"
                | "ram_available_mib"
                | "ram_total_mib"
                | "gpu_percent"
                | "gpu_temperature_c"
                | "vram_available_mib"
                | "vram_total_mib"
        ));
        assert!(v.is_null() || v.is_u64());
    }
}

#[test]
fn offline_command_and_alias() {
    for name in ["/sleepyram", "advise"] {
        let out = app()
            .args([name, "--threads", "3", "--ram", "512"])
            .output()
            .unwrap();
        assert!(out.status.success());
        check(std::str::from_utf8(&out.stdout).unwrap());
    }
    for args in [
        ["advice-mcp", "--allow-unload"],
        ["mcp", "--advice-only"],
        ["/sleepyram", "--apply"],
    ] {
        let out = app().args(args).output().unwrap();
        assert!(!out.status.success() && out.stdout.is_empty());
    }
}

#[test]
fn prompt_and_tool_over_stdio() {
    for mode in ["advice-mcp", "mcp"] {
        let mut child = app()
            .arg(mode)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        for (n,(method,params)) in [
            ("initialize",json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"1"}})),
            ("tools/list",json!({})),
            ("prompts/get",json!({"name":"sleepyram","arguments":{"threads":"3","ram_mib":"512"}})),
            ("tools/call",json!({"name":"sleepyram","arguments":{"threads":3,"ram_mib":512}})),
        ].into_iter().enumerate() {
            writeln!(input,"{}",json!({"jsonrpc":"2.0","id":n,"method":method,"params":params})).unwrap();
            if n==0 {writeln!(input,"{}",json!({"jsonrpc":"2.0","method":"notifications/initialized"})).unwrap();}
        }
        drop(input);
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        let replies: Vec<Value> = std::str::from_utf8(&out.stdout)
            .unwrap()
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect();
        assert_eq!(replies.len(), 4);
        assert_eq!(
            replies[1]["result"]["tools"].as_array().unwrap().len(),
            if mode == "mcp" { 9 } else { 1 }
        );
        check(
            replies[2]["result"]["messages"][0]["content"]["text"]
                .as_str()
                .unwrap(),
        );
        check(
            replies[3]["result"]["structuredContent"]["prompt"]
                .as_str()
                .unwrap(),
        );
    }
}
