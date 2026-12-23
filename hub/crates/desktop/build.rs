//! Puts the app icon into the program.

fn main() {
    println!("cargo:rerun-if-changed=app.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new().set_icon("app.ico").compile().expect("cannot add the app icon");
    }
}
