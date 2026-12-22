//! Local MCP control plane. Claims last up to five minutes and belong to this session.
use crate::{advice, controls, host, runtime::*, state};
use serde_json::{json, Value as V};
use std::{
    collections::HashSet,
    fs,
    io::{self, BufRead, Write},
    path::PathBuf,
    thread,
    time::Duration,
};
fn schema(advice_only: bool) -> V {
    if advice_only {
        return json!({"tools":[advice::tool_schema()]});
    }
    let mut tools = vec![];
    let mut add = |name: &str, desc: &str, props: V, required: &[&str]| {
        tools.push(json!({"name":name,"description":desc,"inputSchema":{"type":"object","properties":props,"required":required,"additionalProperties":false}}))
    };
    let n = json!({"type":"integer","minimum":0});
    let b = json!({"type":"boolean"});
    let s = json!({"type":"string"});
    add(
        "capacity_snapshot",
        "Read aggregate system capacity and live claims",
        json!({}),
        &[],
    );
    add("request_resources","Reserve CPU, memory and optional VRAM. Only include processes you own. Model unload is opt-in.",json!({"threads":n,"ram_mib":n,"vram_mib":n,"seconds":n,"foreground":b,"pids":{"type":"array","items":n},"boost":b,"free_vram_first":b}),&["threads","ram_mib"]);
    add(
        "renew_resources",
        "Renew an unexpired lease",
        json!({"lease":s,"seconds":n}),
        &["lease"],
    );
    add(
        "release_resources",
        "End your lease",
        json!({"lease":s}),
        &["lease"],
    );
    add(
        "free_vram",
        "Ask local model servers to unload models. Requires explicit user opt-in at server launch.",
        json!({}),
        &[],
    );
    add(
        "my_tool_servers",
        "Read tool status for this agent",
        json!({}),
        &[],
    );
    add(
        "sleep_tool_servers",
        "Request sleep for idle tools belonging to this agent",
        json!({"server":s}),
        &[],
    );
    add(
        "keep_tool_server_awake",
        "Request a timed hold for your own tool. Zero releases it.",
        json!({"server":s,"seconds":n}),
        &["server"],
    );
    tools.push(advice::tool_schema());
    json!({"tools":tools})
}
fn board() -> Result<PathBuf> {
    Ok(root()?.join("claims-rust"))
}
pub fn claims() -> Vec<V> {
    let Ok(dir) = board() else { return vec![] };
    let Ok(files) = fs::read_dir(&dir) else {
        return vec![];
    };
    files
        .flatten()
        .filter_map(|entry| {
            let p = entry.path();
            if p.extension()?.to_str()? != "json" {
                return None;
            }
            let x = read(&p);
            let id = u32::try_from(x["owner"].as_u64()?).ok()?;
            if x["until"].as_f64()? > now()
                && Some(x["start"].as_u64()?) == controls::process_start(id)
            {
                Some(x)
            } else {
                None
            }
        })
        .collect()
}
pub fn totals() -> V {
    let mut cpu = controls::Cpu::default();
    cpu.sample();
    thread::sleep(Duration::from_millis(200));
    let util = cpu.sample();
    let (free, total) = available();
    let gpu = host::card();
    json!({"cpu":util,"free":free,"total":total,"gpu":gpu,"slots":slots()})
}
pub fn capacity() -> V {
    let mut v = totals();
    let snap = state::snapshot();
    let own = host::family();
    v["leases"] = json!(claims().len());
    v["your_vram_mib"] = host::vram(&own);
    v["controller"] = if snap["health"] == "Online" {
        json!(controls::mode())
    } else {
        json!("off")
    };
    v
}
fn slots() -> u64 {
    thread::available_parallelism().map_or(1, |n| n.get() as u64)
}
fn number(a: &V, k: &str, d: u64, max: u64) -> Result<u64> {
    a.get(k)
        .map_or(Some(d), V::as_u64)
        .filter(|x| *x <= max)
        .ok_or_else(|| format!("Invalid {k}"))
}
fn permit_unload() -> Result<V> {
    if !std::env::args().any(|s| s == "--allow-unload") {
        return Err("The owner must enable --allow-unload first.".into());
    }
    Ok(host::unload())
}
#[derive(Default)]
struct Session {
    advice_only: bool,
    leases: HashSet<String>,
}
impl Drop for Session {
    fn drop(&mut self) {
        if self.leases.is_empty() {
            return;
        }
        if let Ok(dir) = board() {
            for key in &self.leases {
                let _ = fs::remove_file(dir.join(format!("{key}.json")));
            }
        }
    }
}
impl Session {
    fn tool(&mut self, name: &str, a: &V) -> Result<V> {
        match name {
            "capacity_snapshot" => return Ok(capacity()),
            "free_vram" => return permit_unload(),
            "my_tool_servers" | "sleep_tool_servers" | "keep_tool_server_awake" => {
                let own = host::family();
                let mut reply = vec![];
                let target = a["server"].as_str().unwrap_or("");
                let keep = number(a, "seconds", 600, 3600)?;
                if name == "keep_tool_server_awake" && target.is_empty() {
                    return Err("Name one server".into());
                }
                for r in state::snapshot()["rows"].as_array().unwrap() {
                    let id = r["id"].as_u64().unwrap() as u32;
                    if !own.contains(&id) || (!target.is_empty() && r["server"] != target) {
                        continue;
                    }
                    if name == "my_tool_servers" {
                        reply.push(json!({"server":r["server"],"state":r["state"],"rss_bytes":r["mib"].as_f64().map(|m|(m*1048576.) as u64),"mode":if r["connected"]==true{"connected"}else{"on-demand"},"idle_seconds":r["idle"],"held_seconds":r["held"]}));
                        continue;
                    }
                    let sleep = name == "sleep_tool_servers";
                    if r["connected"] == true
                        || r["timed"] != true
                        || sleep && (r["state"] != "awake" || r["held"] != 0)
                    {
                        continue;
                    }
                    save(
                        &root()?.join("orders").join(format!("{id}.json")),
                        &json!({"sleep":sleep,"at":now(),"keep_until":if sleep||keep==0{0.}else{now()+keep as f64}}),
                    )?;
                    reply.push(r["server"].clone())
                }
                return Ok(V::Array(reply));
            }
            "request_resources" | "renew_resources" | "release_resources" => {}
            _ => return Err("Unknown tool".into()),
        }
        let sec = number(
            a,
            "seconds",
            if name == "renew_resources" { 300 } else { 60 },
            300,
        )?;
        if sec < 1 {
            return Err("Lease duration must be 1 to 300 seconds".into());
        }
        let dir = board()?;
        validate(&dir)?;
        fs::create_dir_all(&dir).map_err(|_| "Cannot create claim board")?;
        let freed = if name == "request_resources" && a["free_vram_first"] == true {
            permit_unload()?
        } else {
            V::Null
        };
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("board.lock"))
            .map_err(|_| "Cannot open claim board")?;
        lock.lock().map_err(|_| "Cannot lock claim board")?;
        let list = claims();
        if name != "request_resources" {
            let key = a["lease"].as_str().unwrap_or("");
            if !self.leases.contains(key) {
                return Ok(json!(false));
            }
            let Some(mut row) = list.into_iter().find(|r| r["id"] == key) else {
                return Ok(json!(false));
            };
            let path = dir.join(format!("{key}.json"));
            if name == "renew_resources" {
                row["until"] = json!(now() + sec as f64);
                save(&path, &row)?
            } else {
                fs::remove_file(path).map_err(|_| "Cannot release")?;
                self.leases.remove(key);
            }
            return Ok(json!(true));
        }
        let threads = number(a, "threads", 0, 4096)?;
        let ram = number(a, "ram_mib", 0, 1 << 30)?;
        let vram = number(a, "vram_mib", 0, 1 << 30)?;
        if threads == 0 || ram == 0 {
            return Err("Positive threads and ram_mib required".into());
        }
        let sum = |k: &str| {
            list.iter()
                .fold(0u64, |t, v| t.saturating_add(v[k].as_u64().unwrap_or(0)))
        };
        let snap = capacity();
        let card = &snap["gpu"];
        let reason = if sum("threads").saturating_add(threads) > slots()
            || snap["cpu"].as_u64().unwrap_or(100) >= 90
        {
            "CPU budget"
        } else if sum("ram").saturating_add(ram + 2048) > snap["free"].as_u64().unwrap_or(0) {
            "RAM reserve"
        } else if vram > 0
            && (sum("vram").saturating_add(vram + 512) > card["free"].as_u64().unwrap_or(0)
                || card["busy"].as_u64().unwrap_or(100) >= 90
                || card["temp"].as_u64().unwrap_or(100) >= 82)
        {
            "GPU budget"
        } else {
            ""
        };
        if !reason.is_empty() {
            return Ok(json!({"granted":false,"reason":reason,"freed":freed}));
        }
        let pid = std::process::id();
        let key = hash(format!("{pid}-{}-{}", now().to_bits(), self.leases.len()));
        let mut targets = vec![];
        if a["boost"] != false {
            let own = host::family();
            let mut ids = a["pids"].as_array().cloned().unwrap_or_default();
            if ids.is_empty() {
                if let Some(p) = host::parent_agent() {
                    ids.push(json!(p))
                }
            }
            for p in ids {
                let id = p
                    .as_u64()
                    .and_then(|n| u32::try_from(n).ok())
                    .filter(|id| own.contains(id))
                    .ok_or("PID outside your process tree")?;
                targets.push(json!([
                    id,
                    controls::process_start(id).ok_or("Unavailable process")?
                ]));
            }
        }
        save(
            &dir.join(format!("{key}.json")),
            &json!({"id":key,"owner":pid,"start":controls::process_start(pid),"threads":threads,"ram":ram,"vram":vram,"targets":targets,"foreground":a["foreground"]==true,"until":now()+sec as f64}),
        )?;
        self.leases.insert(key.clone());
        Ok(
            json!({"granted":true,"lease":key,"seconds":sec,"boosting":targets.iter().map(|t|&t[0]).collect::<Vec<_>>(),"controller_running":snap["controller"]!="off","freed":freed}),
        )
    }
    fn answer(&mut self, v: &V) -> Option<V> {
        let id = v.get("id")?;
        let p = &v["params"];
        let result = match v["method"].as_str()? {
            "initialize" => {
                json!({"protocolVersion":match p["protocolVersion"].as_str(){Some(s@("2024-11-05"|"2025-03-26"|"2025-06-18"|"2025-11-25"))=>s,_=>"2025-11-25"},"capabilities":{"tools":{},"prompts":{}},"serverInfo":{"name":"SleepyRAM","version":env!("CARGO_PKG_VERSION")}})
            }
            "tools/list" => schema(self.advice_only),
            "prompts/list" => advice::prompt_list(),
            "prompts/get" => match advice::get(p) {
                Ok(result) => result,
                Err(message) => {
                    return Some(
                        json!({"jsonrpc":"2.0","id":id,"error":{"code":-32602,"message":message}}),
                    )
                }
            },
            "ping" => json!({}),
            "tools/call" => {
                let res = match p["name"].as_str() {
                    Some("sleepyram") => advice::tool(p.get("arguments")),
                    _ if self.advice_only => Err("This connection only supports sleepyram".into()),
                    name => self.tool(name.unwrap_or(""), &p["arguments"]),
                };
                let error = res.is_err();
                let data = res.unwrap_or_else(|e| json!({"error":e}));
                let structured = if data.is_object() {
                    data.clone()
                } else {
                    json!({"result":data})
                };
                json!({"isError":error,"content":[{"type":"text","text":data.to_string()}],"structuredContent":structured})
            }
            _ => {
                return Some(
                    json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Method not found"}}),
                )
            }
        };
        Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
    }
}
pub fn serve(advice_only: bool) -> Result<V> {
    let mut s = Session {
        advice_only,
        leases: HashSet::new(),
    };
    for line in io::stdin().lock().lines() {
        let line = line.map_err(|_| "Input failed")?;
        let reply = if let Ok(req) = serde_json::from_str(&line) {
            s.answer(&req)
        } else {
            Some(
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Invalid JSON"}}),
            )
        };
        if let Some(v) = reply {
            println!("{v}");
            io::stdout().flush().map_err(|_| "Output failed")?
        }
    }
    Ok(V::Null)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prompt_and_tool_are_discoverable_in_both_modes() {
        for advice_only in [true, false] {
            let mut session = Session {
                advice_only,
                leases: HashSet::new(),
            };
            let mut send = |method, params| {
                session
                    .answer(&json!({"jsonrpc":"2.0","id":"probe","method":method,"params":params}))
                    .unwrap()
            };
            let init = send("initialize", json!({"protocolVersion":"2025-06-18"}));
            assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
            assert!(init["result"]["capabilities"]["prompts"].is_object());
            assert_eq!(
                send("prompts/list", json!({}))["result"]["prompts"][0]["name"],
                "sleepyram"
            );
            let tools = send("tools/list", json!({}));
            assert!(tools["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["name"] == "sleepyram"));
            for bad in [
                json!({"name":"unknown"}),
                json!({"name":"sleepyram","arguments":{"threads":3}}),
                json!({"name":"sleepyram","arguments":{"path":"fake-private-input"}}),
            ] {
                let r = send("prompts/get", bad);
                assert_eq!(r["error"]["code"], -32602);
                assert!(!r.to_string().contains("fake-private-input"));
            }
        }
    }
    #[test]
    fn restricted_connection_denies_even_direct_tool_calls() {
        let mut s = Session {
            advice_only: true,
            leases: HashSet::new(),
        };
        for t in schema(false)["tools"].as_array().unwrap() {
            if t["name"] == "sleepyram" {
                continue;
            }
            let req =
                json!({"id":4,"method":"tools/call","params":{"name":t["name"],"arguments":{}}});
            let reply = s.answer(&req).unwrap();
            assert_eq!(reply["result"]["isError"], true);
            assert_eq!(
                reply["result"]["structuredContent"]["error"],
                "This connection only supports sleepyram"
            );
        }
        assert!(s.leases.is_empty());
    }
    #[test]
    fn protocol() {
        let mut s = Session::default();
        assert_eq!(schema(false)["tools"].as_array().unwrap().len(), 9);
        assert_eq!(schema(true)["tools"].as_array().unwrap().len(), 1);
        assert!(s
            .answer(&json!({"method":"notifications/initialized"}))
            .is_none());
        assert_eq!(
            s.answer(&json!({"id":3,"method":"ping"})).unwrap()["result"],
            json!({})
        );
        assert!(number(&json!({"x":-1}), "x", 0, 300).is_err());
    }
}
