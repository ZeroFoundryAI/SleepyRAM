fn main() {
    println!("cargo:rerun-if-changed=ui/assets/sleepyram.ico");
    tauri_winres::WindowsResource::new()
        .set_icon("ui/assets/sleepyram.ico")
        .set("FileDescription", "SleepyRAM")
        .set("ProductName", "SleepyRAM")
        .compile()
        .expect("Install Windows SDK resource tools");
}
