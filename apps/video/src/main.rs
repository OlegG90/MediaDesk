// Prevents an additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use media_core::media::MediaType;

fn main() {
    shell_common::standalone::run(MediaType::Video, plugin_video::init(), tauri::generate_context!());
}
