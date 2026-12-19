// Nhúng icon + thông tin phiên bản vào file exe (hiện trong Explorer, taskbar, Start).
fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/app.ico");
        res.set("ProductName", "GPU Cache Mover");
        res.set("FileDescription", "GPU Cache Mover");
        res.set("OriginalFilename", "GPU Cache Mover.exe");
        res.set("InternalName", "GPU Cache Mover");
        res.compile().expect("không nhúng được icon vào exe");
    }
    println!("cargo:rerun-if-changed=assets/app.ico");
}
