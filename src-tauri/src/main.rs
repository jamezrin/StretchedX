// A console window would otherwise open next to the app in Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    stretchedx_lib::run();
}
