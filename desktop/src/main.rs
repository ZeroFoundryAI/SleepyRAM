#![windows_subsystem = "windows"]
mod advice;
mod advisor;
mod agent;
mod compare;
mod controls;
mod desktop;
mod gateway;
mod history;
mod host;
mod priority;
mod queue;
mod runtime;
mod sensors;
mod setup;
mod state;
use std::env;
fn command(args: &[String]) -> runtime::Result<serde_json::Value> {
    use serde_json::json;
    let flag = |f: &str| args.windows(2).find(|a| a[0] == f).map(|a| a[1].as_str());
    let cmd = args[0].as_str();
    match cmd{
      "--version" | "-V"=>Ok(json!(env!("CARGO_PKG_VERSION"))),
      "--regulator"=>controls::monitor().map(|_|json!(null)),
      "--resume-local" if args.len()==1=>if controls::mode()=="local" {controls::monitor().map(|_|json!(null))} else {Ok(json!(null))},
      "history" if args.len()<=2=>history::setting(args.get(1).map(String::as_str).unwrap_or("status")),
      "plan" if args.get(1).is_some_and(|s|!s.starts_with('-'))=>queue::plan(&args[1],args.iter().any(|a|a=="--apply")),
      "scan"|"plan"|"show"=>Ok(serde_json::Value::Array(setup::list().as_array().unwrap().iter().filter(|v|flag("--agent").is_none_or(|x|v["agent"]==x)&&flag("--server").is_none_or(|x|v["server"]==x)).cloned().collect())),
      "agents"=>Ok(serde_json::from_str(include_str!("agents.json")).unwrap()),
      "advice-mcp" if args.len() == 1 => agent::serve(true),
      "mcp"|"--mcp"=>match &args[1..] {
          [] => agent::serve(false),
          [opt] if opt == "--allow-unload" => agent::serve(false),
          _ => Err("Use advice-mcp or mcp [--allow-unload]".into()),
      },
      "capacity"=>Ok(agent::capacity()),
      "measure"=>Ok(json!({"gateways":state::snapshot()["rows"],"processes_mib_pid_name":host::inspect()})),
      "audit"=>Ok(host::audit(std::path::Path::new(args.get(1).ok_or("Supply a directory")?))),
      "compare"=>compare::pairs(flag("--pairs").unwrap_or("8").parse().map_err(|_|"Invalid pairs")?),
      "game"=>controls::focus(&match args.get(1).map(String::as_str){Some("auto")|None=>"auto".into(),Some(id)=>format!("game-{id}")}),
      "auto" if args.len()==1||args[1]=="status"=>Ok(state::snapshot()),
      "refresh"=>setup::refresh(flag("--agent").ok_or("Specify --agent")?,flag("--server").ok_or("Specify --server")?,args.iter().any(|a|a=="--yes")),
      "nap" if flag("--min-idle").is_some()=>runtime::nap(flag("--min-idle").unwrap().parse().map_err(|_|"Invalid time")?),
      "status"=>Ok(state::snapshot()),
      "migrate" if args.iter().any(|s|s=="--all")=>{
        if flag("--server").is_some() || flag("--idle").is_some(){return Err("Bulk migration preserves all original options".into())}
        setup::migrate_all(flag("--agent").ok_or("Specify --agent")?,args.iter().any(|s|s=="--yes"))
      }
      "apply"|"restore"|"migrate"=>{
        let agent=flag("--agent").ok_or("Specify --agent")?;
        let server=flag("--server").ok_or("Specify --server")?;
        let mode=match cmd{"restore"=>"managed","migrate"=>"migrate",_=>"direct"};
        let all=setup::list();
        let rows:Vec<_>=all.as_array().unwrap().iter().filter(|v|v["agent"]==agent && v["server"]==server && v["mode"]==mode).collect();
        if rows.len()!=1{return Err("Expected one matching server. Scan again.".into())}
        if !args.iter().any(|s|s=="--yes"){return Err("Review scan first and add --yes to confirm.".into())}
        setup::apply(rows[0]["token"].as_str().unwrap(),flag("--idle").unwrap_or("600").parse().map_err(|_|"Invalid idle time")?,flag("--sleep-mode").unwrap_or("reviewed"))
      }
      "policy"=>runtime::set_priority(args.get(1).ok_or("Missing priority")?,false).map(|_|json!("Saved")),
      "auto"|"focus"|"hold"|"release"|"nap"=>controls::execute(&args.join(":")),
      "--help"|"-h"=>Ok(json!("SleepyRAM [--grid | --widget] [--demo] | worker-pool --workers N --tools NAME[,NAME] -- EXE [ARGS] | agents | scan | status | advice-mcp | mcp [--allow-unload] | capacity | measure | audit DIR | compare | /sleepyram [--threads N --ram MiB --vram MiB] (alias: advise) | refresh --agent ID --server NAME --yes |  plan FILE [--apply] | apply/restore/migrate --agent ID --server NAME [--idle 600] [--sleep-mode automatic|reviewed|connected] --yes | auto local/codex/off | history on/off/status | --resume-local | focus manual/window/game/off | policy normal/below_normal/idle | nap | hold/release PID")),
      _=>Err("Unknown option. Use --help.".into())
    }
}
fn launch() -> runtime::Result<()> {
    let mut args: Vec<String> = env::args().skip(1).collect();
    if args.first().is_some_and(|x| x == "sleepy") {
        args.remove(0);
    }
    if matches!(
        args.first().map(String::as_str),
        Some("--sleepy-ram" | "gateway" | "worker-pool")
    ) {
        return gateway::run(&args);
    }
    if args.is_empty()
        || matches!(
            args[0].as_str(),
            "--grid" | "--dashboard" | "--widget" | "--demo" | "--self-test" | "widget"
        )
    {
        return desktop::launch(&args);
    }
    if matches!(
        args.first().map(String::as_str),
        Some("/sleepyram" | "advise")
    ) {
        println!("{}", advice::cli(&args[1..])?);
        return Ok(());
    }
    let value = command(&args)?;
    if !value.is_null() {
        println!("{value}")
    }
    Ok(())
}
fn main() {
    if let Err(e) = launch() {
        eprintln!("{e}");
        std::process::exit(1)
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn bundled() {
        println!("FIXTURE={}", crate::state::fixture());
        assert_eq!(crate::state::fixture()["demo"], true);
    }
}
