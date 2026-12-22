//! Optional offline worker. It has no account, storage, callback or session state.
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};

fn tool(name: &str) -> Value {
    json!({
        "name":name,
        "inputSchema":{"type":"object","properties":{"text":{"type":"string"}},"required":["text"],"additionalProperties":false},
        "annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}
    })
}

fn result(msg: &Value) -> Option<Value> {
    let p = &msg["params"];
    Some(match msg["method"].as_str()? {
        "initialize" => {
            json!({"protocolVersion":p["protocolVersion"],"serverInfo":{"name":"Offline text","version":"1"},
            "capabilities":{"tools":{},"experimental":{"ai.zerofoundry.sleepyram/stateless":true}}})
        }
        "tools/list" => json!({"tools":[tool("count_words"),tool("measure_text")]}),
        "ping" => json!({}),
        "tools/call" => {
            let args = p["arguments"].as_object()?;
            if args.len() != 1 {
                return None;
            }
            let text = args.get("text")?.as_str()?;
            let stats = match p["name"].as_str()? {
                "count_words" => json!({"words":text.split_whitespace().count()}),
                "measure_text" => json!({"bytes":text.len(),"scalars":text.chars().count()}),
                _ => return None,
            };
            json!({"content":[{"type":"text","text":stats.to_string()}],"structuredContent":stats})
        }
        _ => return None,
    })
}

fn main() -> io::Result<()> {
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let Ok(msg) = serde_json::from_str::<Value>(&line?) else {
            continue;
        };
        let Some(id) = msg.get("id") else { continue };
        let reply = match result(&msg) {
            Some(r) => json!({"jsonrpc":"2.0","id":id,"result":r}),
            None => {
                json!({"jsonrpc":"2.0","id":id,"error":{"code":-32602,"message":"Unsupported request or arguments"}})
            }
        };
        writeln!(out, "{reply}")?;
        out.flush()?;
    }
    Ok(())
}
