//! 给 Windows 可执行文件嵌入图标资源（资源管理器里显示的 exe 图标）。

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=app.rc");
    #[cfg(windows)]
    let _ = embed_resource::compile("app.rc", embed_resource::NONE);
}
