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
