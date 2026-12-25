//! Puts the icon and the version into the Windows program.

use std::{env, fs, path::Path};

const TEMPLATE: &str = "assets/windows.rc";
const ICON: &str = "assets/icon.ico";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={TEMPLATE}");
    println!("cargo:rerun-if-changed={ICON}");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let variable = |name: &str| env::var(name).unwrap();
    let part = |name: &str| variable(&format!("CARGO_PKG_VERSION_{name}"));
    let numbers = format!("{},{},{},0", part("MAJOR"), part("MINOR"), part("PATCH"));
    let icon = Path::new(&variable("CARGO_MANIFEST_DIR")).join(ICON);
    // Resource compilers disagree about quotes in macros, so the values are filled in here.
    let filled = fs::read_to_string(TEMPLATE)
        .expect("could not read the resource file")
        .replace("ICON_PATH", &icon.display().to_string().replace('\\', "/"))
        .replace("VERSION_NUMBERS", &numbers)
        .replace("VERSION_TEXT", &variable("CARGO_PKG_VERSION"));
    let resources = Path::new(&variable("OUT_DIR")).join("windows.rc");
    fs::write(&resources, filled).expect("could not write the resource file");
    embed_resource::compile_for(resources, ["stretchedx"], embed_resource::NONE)
        .manifest_optional()
        .expect("could not add the icon and the version");
}
