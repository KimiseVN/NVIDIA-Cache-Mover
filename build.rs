// Nhúng icon + thông tin phiên bản vào file exe (hiện trong Explorer, taskbar, Start).
fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/app.ico");
        res.set("ProductName", "NVIDIA Cache Mover");
        res.set("FileDescription", "NVIDIA Cache Mover");
        res.set("OriginalFilename", "NVIDIA Cache Mover.exe");
        res.set("InternalName", "NVIDIA Cache Mover");
        res.compile().expect("không nhúng được icon vào exe");
    }
    println!("cargo:rerun-if-changed=assets/app.ico");
}
