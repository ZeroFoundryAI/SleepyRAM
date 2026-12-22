//! Discovery never runs a configured tool. Each change is bound to the exact scanned file.
use crate::runtime::*;
use serde_json::{json, Value as V};
use std::{
    collections::HashSet,
    env, fs,
    path::{Path, PathBuf},
};

struct Item {
    file: PathBuf,
    agent: String,
    fmt: String,
    keys: Vec<String>,
    token: String,
    cmd: String,
    args: Vec<String>,
    mode: String,
    reason: String,
}
fn expand(spec: &str) -> Option<PathBuf> {
    let (head, tail) = spec.split_once('/')?;
    let user = PathBuf::from(env::var_os("USERPROFILE")?);
    let base = match head {
        "~" | "{home}" => user,
        "{appdata}" | "{appcfg}" => PathBuf::from(env::var_os("APPDATA")?),
        "{codex_home}" => env::var_os("CODEX_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| user.join(".codex")),
        "{xdg}" => env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| user.join(".config")),
        _ => return None,
    };
    Some(base.join(tail))
}
fn parse(s: &str, fmt: &str) -> Option<V> {
    let src = s.trim_start_matches('\u{feff}');
    match fmt {
        "toml" => toml::from_str(src).ok(),
        "yaml" => serde_yaml_ng::from_str(src).ok(),
        _ => jsonc_parser::parse_to_serde_value(src, &Default::default())
            .ok()
            .flatten(),
    }
}
fn at<'a>(mut obj: &'a V, keys: &[String]) -> Option<&'a V> {
    for k in keys {
        obj = if obj.is_array() {
            obj.get(k.parse::<usize>().ok()?)?
        } else {
            obj.get(k)?
        };
    }
    Some(obj)
}
fn launch(v: &V) -> Option<(String, Vec<String>)> {
    let obj = if v["command"].is_object() {
        &v["command"]
    } else {
        v
    };
    let c = if !obj["cmd"].is_null() {
        &obj["cmd"]
    } else if !obj["path"].is_null() && v["command"].is_object() {
        &obj["path"]
    } else {
        &obj["command"]
    };
    let mut args = Vec::new();
    let name = if let Some(list) = c.as_array() {
        for a in list.iter().skip(1) {
            args.push(a.as_str()?.into())
        }
        list.first()?.as_str()?
    } else {
        if !obj["args"].is_null() {
            for a in obj["args"].as_array()? {
                args.push(a.as_str()?.into())
            }
        }
        c.as_str()?
    };
    if name.trim().is_empty() {
        None
    } else {
        Some((name.into(), args))
    }
}
fn eligible(e: &V, name: &str) -> &'static str {
    if e["enabled"] == false || e["disabled"] == true {
        return "Disabled";
    }
    if ["url", "uri", "httpUrl", "serverUrl"]
        .iter()
        .any(|k| e.get(k).is_some())
        || !matches!(e["type"].as_str(), None | Some("stdio" | "local"))
    {
        return "Remote or non-stdio";
    }
    let Some((cmd, args)) = launch(e) else {
        return "Manual setup required";
    };
    if args.first().is_some_and(|s| s == "--sleepy-ram") {
        if !Path::new(&cmd).file_name().is_some_and(|s| {
            s.to_string_lossy()
                .to_ascii_lowercase()
                .starts_with("sleepyram")
        }) || !args.iter().any(|a| a == "--")
        {
            return "Another gateway";
        }
        return "";
    }
    if args.iter().any(|s| s == "--sleepy-ram")
        && !args.iter().any(|a| a.ends_with("sleepy_gateway.py"))
    {
        return "Another gateway";
    }
    if args.iter().any(|a| a == "--stateful") {
        return "Keep stateful sessions connected";
    }
    let label = format!("{name} {cmd} {}", args.join(" ")).to_lowercase();
    if [
        "playwright",
        "browser",
        "puppeteer",
        "selenium",
        "desktop-control",
        "chrome",
        "computer",
    ]
    .iter()
    .any(|k| label.contains(k))
    {
        return "Keep stateful sessions connected";
    }
    if label.contains("${") || cmd.starts_with('$') {
        return "Agent variable expansion";
    }
    ""
}
fn inspect_file(path: &Path, agent: &str, fmt: &str, groups: &[String], text: &str) -> Vec<Item> {
    let mut entries = vec![];
    let Some(doc) = parse(text, fmt) else {
        return entries;
    };
    let mut paths = groups.iter().map(|s| vec![s.clone()]).collect::<Vec<_>>();
    if agent == "claude-code" {
        if let Some(projects) = doc["projects"].as_object() {
            for (k, v) in projects {
                if v["hasTrustDialogAccepted"] == true {
                    paths.push(vec!["projects".into(), k.clone(), "mcpServers".into()])
                }
            }
        }
    }
    for folder in paths {
        let Some(map) = at(&doc, &folder) else {
            continue;
        };
        let pairs: Vec<_> = if let Some(o) = map.as_object() {
            o.iter().map(|(k, v)| (k.clone(), v)).collect()
        } else if let Some(a) = map.as_array() {
            a.iter()
                .enumerate()
                .map(|(i, v)| (i.to_string(), v))
                .collect()
        } else {
            continue;
        };
        for (k, v) in pairs {
            let mut keys = folder.clone();
            keys.push(k.clone());
            let (cmd, args) = launch(v).unwrap_or_default();
            let mode = if args.first().is_some_and(|s| s == "--sleepy-ram") {
                "managed"
            } else if args.iter().any(|s| s == "--sleepy-ram") {
                "migrate"
            } else {
                "direct"
            };
            let token = hash(format!("{}|{}|{}", path.display(), json!(keys), hash(text)));
            entries.push(Item {
                file: path.to_owned(),
                agent: agent.into(),
                fmt: fmt.into(),
                keys,
                token,
                cmd,
                args,
                mode: mode.into(),
                reason: eligible(v, &k).into(),
            });
        }
    }
    entries
}
fn scan() -> Vec<Item> {
    let registry: V = serde_json::from_str(include_str!("agents.json")).unwrap();
    let mut seen = HashSet::new();
    let mut items = vec![];
    for a in registry.as_array().unwrap() {
        if a["manual"] == true {
            continue;
        }
        let groups = a["containers"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|c| c[0].as_str().filter(|s| *s != "projects").map(String::from))
            .collect::<Vec<_>>();
        for os in ["win", "all"] {
            for raw in a["paths"][os].as_array().into_iter().flatten() {
                let Some(path) = raw.as_str().and_then(expand) else {
                    continue;
                };
                if !path.is_file()
                    || path.is_symlink()
                    || validate(&path).is_err()
                    || !seen.insert(path.to_string_lossy().to_lowercase())
                    || path.metadata().is_ok_and(|m| m.len() > 32 * 1024 * 1024)
                {
                    continue;
                }
                if let Ok(text) = fs::read_to_string(&path) {
                    items.extend(inspect_file(
                        &path,
                        a["id"].as_str().unwrap(),
                        a["fmt"].as_str().unwrap(),
                        &groups,
                        &text,
                    ))
                }
            }
        }
    }
    items
}
fn public(x: &Item) -> V {
    let name = x.keys.last().unwrap();
    json!({"agent":x.agent,"server":name,"scope":if x.keys.len()>2{"Trusted project"}else{"User"},"mode":x.mode,"reason":x.reason,"token":x.token,"program":Path::new(&x.cmd).file_name().unwrap_or_default().to_string_lossy()})
}
pub fn list() -> V {
    V::Array(scan().iter().map(public).collect())
}
fn modified(entry: &V, cmd: &str, args: &[String]) -> V {
    let mut result = entry.clone();
    if entry["command"].is_array() {
        result["command"] = json!(std::iter::once(cmd.to_string())
            .chain(args.iter().cloned())
            .collect::<Vec<_>>())
    } else {
        let (obj, key) = if entry["command"].is_object() {
            (&mut result["command"], "path")
        } else if entry["cmd"].is_string() {
            (&mut result, "cmd")
        } else {
            (&mut result, "command")
        };
        obj[key] = json!(cmd);
        if args.is_empty() {
            obj.as_object_mut().unwrap().remove("args");
        } else {
            obj["args"] = json!(args);
        }
    }
    result
}
fn render(text: &str, x: &Item, new: &V) -> Result<String> {
    let src = text.trim_start_matches('\u{feff}');
    let bom = &text[..text.len() - src.len()];
    let mut parsed = parse(text, &x.fmt).ok_or("Cannot parse settings")?;
    let mut cell = &mut parsed;
    for k in &x.keys {
        cell = if cell.is_array() {
            &mut cell[k.parse::<usize>().map_err(|_| "Invalid list")?]
        } else {
            &mut cell[k]
        };
    }
    let old = cell.clone();
    *cell = new.clone();
    let bytes = match x.fmt.as_str() {
        "toml" => {
            let mut doc = src
                .parse::<toml_edit::DocumentMut>()
                .map_err(|_| "Cannot safely rewrite this TOML file")?;
            let mut target = doc.as_item_mut();
            for k in &x.keys {
                target = target
                    .get_mut(k.as_str())
                    .ok_or("Unexpected TOML settings")?
            }
            let tab = target.as_table_like_mut().ok_or("Unexpected TOML table")?;
            tab.insert(
                "command",
                toml_edit::value(new["command"].as_str().ok_or("Missing command")?),
            );
            if let Some(a) = new["args"].as_array() {
                let mut arr = toml_edit::Array::new();
                for v in a {
                    arr.push(v.as_str().ok_or("Invalid argument")?);
                }
                tab.insert("args", toml_edit::value(arr));
            } else {
                tab.remove("args");
            }
            doc.to_string()
        }
        "yaml" => serde_yaml_ng::to_string(&parsed).map_err(|_| "Unsupported YAML")?,
        _ => {
            use jsonc_parser::common::Ranged;
            let ast = jsonc_parser::parse_to_ast(src, &Default::default(), &Default::default())
                .map_err(|_| "Cannot parse JSON")?;
            let mut obj = ast.value.as_ref().ok_or("Empty settings")?;
            for k in &x.keys {
                let table = obj.as_object().ok_or("Unsupported settings object")?;
                if table
                    .properties
                    .iter()
                    .filter(|p| p.name.as_str() == k)
                    .count()
                    != 1
                {
                    return Err("Ambiguous server entry".into());
                }
                obj = &table.get(k).unwrap().value;
            }
            let mut s = src.to_string();
            let range = obj.range();
            let indent = src[..range.start]
                .rsplit('\n')
                .next()
                .unwrap_or("")
                .chars()
                .take_while(|c| c.is_whitespace())
                .collect::<String>();
            let entry = serde_json::to_string_pretty(new)
                .unwrap()
                .replace('\n', &format!("\n{indent}"));
            s.replace_range(range.start..range.end, &entry);
            s
        }
    };
    if parse(&bytes, &x.fmt).as_ref() != Some(&parsed) || old == *new {
        return Err("Settings verification failed. No change made.".into());
    }
    Ok(format!("{bom}{bytes}"))
}
pub fn apply(token: &str, idle: u64) -> Result<V> {
    let base = root()?;
    fs::create_dir_all(&base).map_err(|_| "Cannot create local folder")?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(base.join("desktop-write.lock"))
        .map_err(|_| "Cannot lock settings")?;
    lock.try_lock().map_err(|_| "Another change is running")?;
    let x = scan()
        .into_iter()
        .find(|x| x.token == token)
        .ok_or("Settings changed. Scan again.")?;
    if !x.reason.is_empty() {
        return Err(x.reason.clone());
    }
    let text = fs::read_to_string(&x.file).map_err(|_| "Cannot read settings")?;
    if hash(format!(
        "{}|{}|{}",
        x.file.display(),
        json!(x.keys),
        hash(&text)
    )) != token
    {
        return Err("Settings changed. Scan again.".into());
    }
    let doc = parse(&text, &x.fmt).ok_or("Invalid agent settings")?;
    let original = at(&doc, &x.keys).ok_or("Missing server")?;
    let (cmd, args) = if x.mode == "direct" {
        (x.cmd.clone(), x.args.clone())
    } else {
        let sep = x
            .args
            .iter()
            .position(|s| s == "--")
            .ok_or("Unknown wrapper")?;
        (
            x.args.get(sep + 1).ok_or("Missing launch command")?.clone(),
            x.args[sep + 2..].to_vec(),
        )
    };
    let desired = if x.mode == "managed" {
        modified(original, &cmd, &args)
    } else {
        // A stable per-user copy keeps agent launchers valid after Downloads is cleaned.
        let bytes = fs::read(env::current_exe().map_err(|_| "Missing executable")?)
            .map_err(|_| "Cannot read executable")?;
        let target = base
            .join("bin")
            .join(format!("SleepyRAM-{}.exe", &hash(&bytes)[..16]));
        validate(&target)?;
        if !target.exists() {
            replace(&target, &bytes).map_err(|_| "Cannot install the per-user executable")?;
        }
        if fs::read(&target).ok().as_deref() != Some(bytes.as_slice()) {
            return Err("Installed file does not match this build".into());
        }
        let mut argv = vec![
            "--sleepy-ram".into(),
            "--client".into(),
            x.agent.clone(),
            "--name".into(),
            x.keys.last().unwrap().clone(),
            "--scope".into(),
            hash(json!(x.keys).to_string())[..16].into(),
            "--idle".into(),
            idle.clamp(5, 86400).to_string(),
            "--".into(),
            cmd,
        ];
        argv.extend(args);
        modified(original, &target.to_string_lossy(), &argv)
    };
    let rendered = render(&text, &x, &desired)?;
    let backup = base.join("backups").join(format!(
        "{}-{}-{}.bak",
        x.agent,
        now().to_bits(),
        &token[..12]
    ));
    validate(&backup)?;
    replace(&backup, text.as_bytes()).map_err(|_| "Cannot back up settings")?;
    if fs::read(&x.file).ok().as_deref() != Some(text.as_bytes()) {
        return Err("Another program edited this file. Scan again.".into());
    }
    replace(&x.file, rendered.as_bytes())
        .map_err(|_| "Cannot save settings. Close the agent and retry.")?;
    Ok(
        json!({"message":"Saved with a local backup. Restart the agent to load the change.","servers":list()}),
    )
}
pub fn refresh(agent: &str, server: &str, yes: bool) -> Result<V> {
    if !yes {
        return Err("Refresh launches the configured tool. Confirm with --yes".into());
    }
    let mut all = scan().into_iter().filter(|x| {
        x.agent == agent
            && x.keys.last().is_some_and(|v| v == server)
            && x.reason.is_empty()
            && x.mode == "managed"
    });
    let x = all.next().ok_or("Choose a managed tool")?;
    if all.next().is_some() {
        return Err("Ambiguous tool".into());
    }
    let mut args = x.args;
    let i = args
        .iter()
        .position(|a| a == "--")
        .ok_or("Invalid gateway arguments")?;
    args.insert(i, "--refresh".into());
    let config = parse(
        &fs::read_to_string(&x.file).map_err(|_| "Missing settings")?,
        &x.fmt,
    )
    .ok_or("Invalid settings")?;
    let mut cmd = background(&env::current_exe().map_err(|_| "Missing executable")?);
    if let Some(entry) = at(&config, &x.keys) {
        if let Some(vars) = entry["env"].as_object() {
            for (k, v) in vars {
                if let Some(s) = v.as_str() {
                    cmd.env(k, s);
                }
            }
        }
        if let Some(p) = entry["cwd"].as_str() {
            cmd.current_dir(p);
        }
    }
    if !cmd.args(args).status().is_ok_and(|s| s.success()) {
        return Err("Catalog refresh failed".into());
    }
    Ok(json!({"message":"Catalog refreshed"}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keep_settings() {
        for(fmt,src,group) in [("jsonc","// hello\n{\"servers\":{\"x\":{\"command\":\"node\",\"env\":{\"KEY\":\"example\"}},\"y\":{\"url\":\"https://localhost\"}}}","servers"),
   ("toml","# unchanged\n[mcp_servers.x]\ncommand='node'\nargs=['file.js']\n[mcp_servers.x.env]\nKEY='example'\n","mcp_servers"),
   ("yaml","extensions:\n  x:\n    cmd: node\n    enabled: true\n","extensions")]{
      let items=inspect_file(Path::new("config"),"test",fmt,&[group.into()],src);
      let x=items.iter().find(|x|x.keys.last().unwrap()=="x").unwrap();
      let doc=parse(src,fmt).unwrap();
      let new=modified(at(&doc,&x.keys).unwrap(),"SleepyRAM.exe",&["--sleepy-ram".into(),"--".into(),"node".into()]);
      let result=render(src,x,&new).unwrap();
      assert!(result.contains("SleepyRAM.exe"));
      if fmt=="jsonc"{assert!(result.starts_with("// hello"));assert!(items.iter().any(|x|!x.reason.is_empty()))}
   }
    }
}
