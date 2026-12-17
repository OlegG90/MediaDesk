// Prevents an additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use media_core::media::MediaType;

fn main() {
    shell_common::standalone::run(MediaType::Music, plugin_music::init(), tauri::generate_context!());
}
