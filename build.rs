fn main() {
    println!("cargo:rerun-if-changed=ui/logo.ico");
    winresource::WindowsResource::new()
        .set_icon("ui/logo.ico")
        .compile()
        .unwrap();
}
