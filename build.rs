fn main() {
    println!("cargo:rerun-if-changed=assets/vortex.ico");
    if std::path::Path::new("assets/vortex.ico").exists() {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("assets/vortex.ico").set("ProductName", "Vortex Hub").set("FileDescription", "Vortex Hub");
        r.compile().expect("recursos do Windows");
    }
}
