fn main() {
    tauri_plugin::Builder::new(&["music_info", "set_tags", "rename_preview", "rename_apply", "open_file"]).build();
}
