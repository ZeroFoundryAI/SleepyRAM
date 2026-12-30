//! End-to-end configuration checks with a new profile and no interpreters in PATH.
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};
struct Profile(PathBuf);
impl Drop for Profile {
    fn drop(&mut self) {
        if self
            .0
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("SleepyRAM-QA-")
        {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}
fn run(home: &Path, args: &[&str], ok: bool) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_SleepyRAM"))
        .env("USERPROFILE", home)
        .env("HOME", home)
        .env("LOCALAPPDATA", home)
        .env("TEMP", home)
        .env("TMP", home)
        .env("APPDATA", home)
        .env("CODEX_HOME", home.join(".codex"))
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("SLEEPY_RAM_HOME", home.join("SleepyRAM"))
        .env("PATH", "")
        .current_dir(home)
        .args(args)
        .output()
        .unwrap();
    assert_eq!(
        out.status.success(),
        ok,
        "{:?} {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    if ok {
        serde_json::from_slice(&out.stdout).unwrap()
    } else {
        Value::Null
    }
}
#[test]
fn history_is_opt_in_and_startup_respects_off_and_codex_modes() {
    let id = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir = Profile(std::env::temp_dir().join(format!("SleepyRAM-QA-start-{id}")));
    let home = &dir.0;
    let control = home.join("SleepyRAM/control");
    fs::create_dir_all(&control).unwrap();
    assert_eq!(run(home, &["history"], true)["enabled"], false);
    assert_eq!(run(home, &["history","on"], true)["enabled"], true);
    assert_eq!(run(home, &["status"], true)["history_enabled"], true);
    for mode in ["off", "codex"] {
        let settings = control.join("settings.json");
        let expected = json!({"mode":mode}).to_string();
        fs::write(&settings, &expected).unwrap();
        let result = Command::new(env!("CARGO_BIN_EXE_SleepyRAM"))
            .env("USERPROFILE", home)
            .env("LOCALAPPDATA", home)
            .env("SLEEPY_RAM_HOME",home.join("SleepyRAM"))
            .arg("--resume-local").output().unwrap();
        assert!(result.status.success() && result.stdout.is_empty());
        assert!(!control.join("live.json").exists());
        assert_eq!(fs::read_to_string(settings).unwrap(), expected);
    }
    assert_eq!(run(home, &["history","off"], true)["enabled"], false);
    assert!(!control.join("history").exists());
}
#[test]
fn expired_status_is_skipped_and_reused_path_is_seen_again() {
    let id = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir = Profile(std::env::temp_dir().join(format!("SleepyRAM-QA-beat-{id}")));
    let beats = dir.0.join("SleepyRAM/gateways");
    fs::create_dir_all(&beats).unwrap();
    let pid = std::process::id();
    let file = beats.join(format!("{pid}.json"));
    fs::write(&file, "{").unwrap();
    assert_eq!(run(&dir.0, &["status"], true)["warning"], true);
    let old = SystemTime::now() - std::time::Duration::from_secs(90);
    fs::File::options().write(true).open(&file).unwrap().set_modified(old).unwrap();
    let snapshot = run(&dir.0, &["status"], true);
    assert_eq!(snapshot["warning"], false);
    assert_eq!(snapshot["rows"], json!([]));
    assert_eq!(fs::read_to_string(&file).unwrap(), "{");
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs_f64();
    let beat = json!({"server":"Files","state":"asleep","gateway_pid":pid,"updated_at":now});
    fs::write(&file, beat.to_string()).unwrap();
    assert_eq!(run(&dir.0, &["status"], true)["rows"][0]["server"], "Files");
}
#[test]
fn single_file_setup_and_restore() {
    let dir = Profile(std::env::temp_dir().join(
        format!("SleepyRAM-QA-{}",SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()),
    ));
    let home = &dir.0;
    fs::create_dir(home).unwrap();
    fs::create_dir(home.join(".codex")).unwrap();
    let target = home.join(".codex/config.toml");
    let original="# retained\n[mcp_servers.files]\ncommand = 'fixture.exe'\nargs = ['one two','--three']\n[mcp_servers.files.env]\nKEY = 'fake-local-value'\n[mcp_servers.api]\nurl='https://example.invalid/'\n";
    fs::write(&target, original).unwrap();
    let before = run(home, &["scan"], true);
    assert!(!before.to_string().contains("fake-local-value"));
    assert_eq!(before.as_array().unwrap().len(), 2);
    run(
        home,
        &["apply", "--agent", "codex", "--server", "api", "--yes"],
        false,
    );
    run(
        home,
        &["apply", "--agent", "codex", "--server", "files"],
        false,
    );
    assert_eq!(fs::read_to_string(&target).unwrap(), original);
    run(
        home,
        &[
            "apply", "--agent", "codex", "--server", "files", "--idle", "60", "--yes",
        ],
        true,
    );
    let doc: Value = toml::from_str(&fs::read_to_string(&target).unwrap()).unwrap();
    let entry = &doc["mcp_servers"]["files"];
    assert_eq!(entry["args"][0], "--sleepy-ram");
    assert_eq!(entry["env"]["KEY"], "fake-local-value");
    let installed = Path::new(entry["command"].as_str().unwrap());
    assert_eq!(
        fs::read(installed).unwrap(),
        fs::read(env!("CARGO_BIN_EXE_SleepyRAM")).unwrap()
    );
    assert!(Command::new(installed)
        .env("PATH", "")
        .current_dir(home)
        .arg("--help")
        .output()
        .unwrap()
        .status
        .success());
    run(
        home,
        &["restore", "--agent", "codex", "--server", "files", "--yes"],
        true,
    );
    assert_eq!(
        toml::from_str::<Value>(&fs::read_to_string(&target).unwrap()).unwrap(),
        toml::from_str::<Value>(original).unwrap()
    );
    let claude = home.join(".claude.json");
    let legacy = json!({"mcpServers":{"search":{"command":"python","args":["-E","-B","sleepy_gateway.py","--sleepy-ram","--name","search","--","tool.exe","--find"]}}});
    fs::write(&claude, legacy.to_string()).unwrap();
    run(
        home,
        &[
            "migrate",
            "--agent",
            "claude-code",
            "--server",
            "search",
            "--yes",
        ],
        true,
    );
    run(
        home,
        &[
            "restore",
            "--agent",
            "claude-code",
            "--server",
            "search",
            "--yes",
        ],
        true,
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(&claude).unwrap()).unwrap()["mcpServers"]
            ["search"],
        json!({"command":"tool.exe","args":["--find"]})
    );
    assert_eq!(
        home.join("SleepyRAM/backups").read_dir().unwrap().count(),
        4
    );
    run(home, &["focus", "manual"], true);
    let status = run(home, &["status"], true);
    assert_eq!(status["focus"], "Manual");
    assert_eq!(status["protected"], false);
    assert_eq!(status["health"], "Offline");
    run(home, &["focus", "off"], true);
}

#[test]
fn migration_preserves_scopes_and_protection_and_fails_closed() {
    let dir = Profile(std::env::temp_dir().join(
        format!("SleepyRAM-QA-{}",SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()),
    ));
    let home = &dir.0;
    fs::create_dir(home).unwrap();
    let file = home.join(".claude.json");
    let tool = |scope: &str| json!({"type":"stdio","command":"python.exe","env":{"LOCAL":"unchanged"},"cwd":"safe folder","args":["-E","-B","sleepy_gateway.py","--sleepy-ram","--name","browser","--client","claude-code","--stateful","--scope",scope,"--idle","900","--startup","45","--","node.exe","server.js","--","--name"]});
    let mut original = json!({"projects":{"one":{"hasTrustDialogAccepted":true,"mcpServers":{"browser":tool("first")}},"two":{"hasTrustDialogAccepted":true,"mcpServers":{"browser":tool("second")}},"other":{"hasTrustDialogAccepted":false,"mcpServers":{"browser":tool("third")}}},"mcpServers":{"remote":{"url":"https://example.invalid"},"node_repl":{"command":"node_repl.exe"},"sculta":{"command":"node","args":["sculta-mcp.mjs"]}}});
    let args = ["migrate", "--agent", "claude-code", "--all", "--yes"];
    let mut bad = original.clone();
    bad["projects"]["two"]["mcpServers"]["browser"]["args"][7] = json!("different-client");
    fs::write(&file, bad.to_string()).unwrap();
    run(home, &args, false);
    assert_eq!(fs::read_to_string(&file).unwrap(), bad.to_string());
    let before = original.to_string();
    fs::write(&file, &before).unwrap();
    let plan = run(home, &args[..4], true);
    assert_eq!(plan, json!({"count":2,"saved":false}));
    assert_eq!(fs::read_to_string(&file).unwrap(), before);
    assert_eq!(run(home, &args, true)["count"], 2);
    let actual: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    for key in ["one", "two"] {
        let updated = &actual["projects"][key]["mcpServers"]["browser"];
        assert!(Path::new(updated["command"].as_str().unwrap()).is_file());
        let expected = &mut original["projects"][key]["mcpServers"]["browser"];
        expected["command"] = updated["command"].clone();
        expected["args"].as_array_mut().unwrap().drain(..3);
    }
    assert_eq!(actual, original);
    let backups: Vec<_> = home.join("SleepyRAM/backups").read_dir().unwrap().collect();
    assert_eq!(backups.len(), 1);
    assert_eq!(
        fs::read_to_string(backups[0].as_ref().unwrap().path()).unwrap(),
        before
    );
    assert_eq!(run(home, &args, true)["count"], 0);
    assert!(run(home, &["scan", "--agent", "claude-code"], true)
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["mode"] == "direct")
        .all(|r| r["reason"] != ""));
}
