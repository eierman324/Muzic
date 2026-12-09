// Windows: embed the icon as resource 1, which is where the window and taskbar take it from.
fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new().set_icon("../../assets/icon.ico").compile().expect("embedding the icon");
    }
}
