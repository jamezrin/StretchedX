pub mod automation;
pub mod backend;
pub mod domain;
pub mod error;
pub mod integrations;
pub mod process;
pub mod storage;

pub fn run() {
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("error while running GameResX");
}
