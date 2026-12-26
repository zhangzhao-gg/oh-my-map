//! [INPUT]: Windows 图标与版本
//! [OUTPUT]: EXE 资源段
//! [POS]: 只在原生 Windows 工具链上运行
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=tools/map.ico");
        winresource::WindowsResource::new()
            .set_icon("tools/map.ico")
            .compile()
            .expect("地图图标编译失败");
    }
}
