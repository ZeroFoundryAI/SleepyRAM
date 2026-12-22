//! Optional Codex advice. Only bounded aggregate measurements leave the program.
use crate::runtime::*;
use serde_json::{json, Value as V};
use std::{
    env, fs,
    io::Write,
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
const MODEL: &str = "gpt-6.3-astra";
struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        for n in ["schema.json", "answer.json", "errors.txt"] {
            let _ = fs::remove_file(self.0.join(n));
        }
        let _ = fs::remove_dir(&self.0);
    }
}
fn execute(cmd: &mut Command, wait: u64) -> Result<()> {
    let mut child = cmd
        .spawn()
        .map_err(|_| "Install the Codex CLI and sign in with ChatGPT.")?;
    let t = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(code)) => {
                return if code.success() {
                    Ok(())
                } else {
                    Err("Codex unavailable. Check your login and model access.".into())
                }
            }
            Ok(None) if t.elapsed().as_secs() < wait => thread::sleep(Duration::from_millis(100)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Codex did not respond in time".into());
            }
        }
    }
}
pub fn ask(cpu: u64, free: u64, threads: u64, ram: u64, vram: u64) -> Result<V> {
    let exe=env::split_paths(&env::var_os("PATH").unwrap_or_default()).filter(|p|p.is_absolute()).flat_map(|p|[p.join("codex.exe"),p.join("node_modules/@openai/codex/node_modules/@openai/codex-win32-x64/vendor/x86_64-pc-windows-msvc/bin/codex.exe"),p.join("node_modules/@openai/codex/vendor/x86_64-pc-windows-msvc/bin/codex.exe")]).find(|p|p.is_file()).ok_or("Install the Codex CLI and sign in with ChatGPT.")?;
    let dir = env::temp_dir().join(format!(
        "SleepyRAM-advice-{}-{}",
        std::process::id(),
        now().to_bits()
    ));
    fs::create_dir(&dir).map_err(|_| "Cannot create private advice directory")?;
    let _guard = Temp(dir.clone());
    let make = || {
        let mut c = Command::new(&exe);
        c.creation_flags(0x08000000)
            .current_dir(&dir)
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        for k in [
            "PATH",
            "SYSTEMROOT",
            "WINDIR",
            "USERPROFILE",
            "LOCALAPPDATA",
            "APPDATA",
            "HOME",
            "HOMEDRIVE",
            "HOMEPATH",
            "TEMP",
            "TMP",
            "PATHEXT",
            "COMSPEC",
            "CODEX_HOME",
            "PROGRAMFILES",
            "PROGRAMDATA",
            "LANG",
        ] {
            if let Some(v) = env::var_os(k) {
                c.env(k, v);
            }
        }
        c
    };
    let err = || fs::File::create(dir.join("errors.txt")).map_err(|_| "Cannot capture response");
    let out = || fs::File::create(dir.join("answer.json")).map_err(|_| "Cannot capture response");
    execute(
        make()
            .args(["login", "status"])
            .stdout(out()?)
            .stderr(err()?),
        12,
    )?;
    let read = |name: &str| fs::read_to_string(dir.join(name)).unwrap_or_default();
    if !format!("{}{}", read("errors.txt"), read("answer.json"))
        .to_lowercase()
        .contains("logged in using chatgpt")
    {
        return Err("Run codex login with ChatGPT first".into());
    }
    let schema = json!({"type":"object","additionalProperties":false,"properties":{"decision":{"type":"string","enum":["BALANCED","CONSERVE"]},"why":{"type":"string"},"next_measurement":{"type":"string"}},"required":["decision","why","next_measurement"]});
    let mut f = fs::File::create(dir.join("schema.json")).map_err(|_| "Cannot write schema")?;
    write!(f, "{schema}").map_err(|_| "Cannot write schema")?;
    drop(f);
    let mut cmd = make();
    cmd.args([
        "--ask-for-approval",
        "never",
        "exec",
        "--ephemeral",
        "--ignore-user-config",
        "--skip-git-repo-check",
        "--sandbox",
        "read-only",
        "--model",
        MODEL,
        "-c",
        "web_search=\"disabled\"",
        "-c",
        "project_doc_max_bytes=0",
        "--output-schema",
        "schema.json",
        "--color",
        "never",
    ]);
    for k in [
        "shell_tool",
        "unified_exec",
        "view_image",
        "apps",
        "plugins",
        "memories",
        "hooks",
        "multi_agent",
    ] {
        cmd.args(["--disable", k]);
    }
    let sample = json!({"cpu_pct":cpu,"available_mib":free,"requested_threads":threads,"requested_ram_mib":ram,"requested_vram_mib":vram,"gpu":crate::host::card()});
    cmd.arg(format!("Use only these resource totals. Choose CONSERVE to protect foreground work under pressure or BALANCED. Provide one short reason and a next measurement. {sample}")).stdout(out()?).stderr(err()?);
    execute(&mut cmd, 90)?;
    if !read("errors.txt")
        .lines()
        .any(|l| l.strip_prefix("model:").is_some_and(|s| s.trim() == MODEL))
    {
        return Err("Unconfirmed model".into());
    }
    let result: V = serde_json::from_str(&read("answer.json")).map_err(|_| "Invalid advice")?;
    if !matches!(result["decision"].as_str(), Some("BALANCED" | "CONSERVE"))
        || !["why", "next_measurement"].iter().all(|s| {
            result[s]
                .as_str()
                .is_some_and(|v| !v.is_empty() && v.len() <= 800)
        })
    {
        return Err("Unsupported response".into());
    }
    Ok(result)
}
