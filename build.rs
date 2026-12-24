//! Puts the icon and the version into the Windows program.

fn main() {
    println!("cargo:rerun-if-changed=assets/windows.rc");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    let part = |name: &str| std::env::var(format!("CARGO_PKG_VERSION_{name}")).unwrap();
    let numbers = [part("MAJOR"), part("MINOR"), part("PATCH"), "0".into()].join(",");
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let macros = [
        format!("VERSION_NUMBERS={numbers}"),
        format!("VERSION_TEXT=\"{version}\""),
    ];
    // Does nothing for other systems.
    embed_resource::compile_for("assets/windows.rc", ["stretchedx"], macros)
        .manifest_optional()
        .expect("could not add the icon and the version");
}
