#![cfg(target_os = "linux")]

#[test]
fn native_clipboard_round_trip_when_explicitly_requested() {
    if std::env::var_os("STRETCHEDX_NATIVE_CLIPBOARD_SMOKE").is_none() {
        return;
    }

    let expected = "Stretched X native clipboard smoke";
    let mut clipboard = arboard::Clipboard::new().expect("connect to the native clipboard");
    clipboard
        .set_text(expected)
        .expect("write text through the clipboard backend used by the Tauri plugin");
    assert_eq!(
        clipboard.get_text().expect("read native clipboard text"),
        expected
    );
}
