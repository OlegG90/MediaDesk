fn main() {
    tauri_plugin::Builder::new(&[
        "video_info",
        "open_file",
        "rename_preview",
        "rename_apply",
        "name_templates",
        "set_name_templates",
    ]).build();
}
