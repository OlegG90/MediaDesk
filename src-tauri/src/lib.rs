mod actions_cmds;
mod books;
mod books_cmds;
mod library_cmds;
mod music;
mod music_cmds;
mod system_cmds;
mod tray;
mod video;
mod video_cmds;

use media_core::library::Library;
use media_core::store::{self, Store};

/// Names the settings file and the library cache.
const APP_NAME: &str = "mediahub";

pub(crate) type CmdResult<T> = Result<T, String>;

pub fn run() {
    let state_file = store::state_file(APP_NAME);
    let cache_file = store::cache_dir(&state_file, APP_NAME).join("library.json");
    tauri::Builder::default()
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(Library::load(cache_file))
        .manage(video_cmds::VideoInfoCache::default())
        .manage(music_cmds::MusicInfoCache::default())
        .manage(Store::load(state_file))
        .invoke_handler(tauri::generate_handler![
            library_cmds::sources,
            library_cmds::add_source,
            library_cmds::remove_source,
            library_cmds::rescan,
            library_cmds::entries,
            system_cmds::get_settings,
            system_cmds::set_tray,
            system_cmds::set_autostart,
            system_cmds::pick_folder,
            video_cmds::video_info,
            video_cmds::open_file,
            music_cmds::music_info,
            music_cmds::set_tags,
            music_cmds::rename_preview,
            music_cmds::rename_apply,
            books_cmds::breader_status,
            books_cmds::open_book,
            books_cmds::set_breader_path,
            actions_cmds::actions,
            actions_cmds::add_action,
            actions_cmds::remove_action,
            actions_cmds::run_action,
        ])
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if tray::keep_open(window) {
                    api.prevent_close();
                }
            }
        })
        .setup(|app| {
            library_cmds::start_poller(app.handle().clone());
            open_window(app.handle())?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running MediaHub");
}

/// Blocks the WebView's native context menu everywhere. MediaHub has no
/// right-click menu of its own yet; the native one would offer the browser's
/// (Back, Reload, Inspect) and mislead. Custom context menus (actions, open
/// with) come as features land and will be enabled then. Edit fields keep
/// theirs: the native cut/copy/paste stays useful.
const NO_CONTEXT_MENU_SCRIPT: &str =
    "document.addEventListener('contextmenu', e => { if (e.target instanceof Element && e.target.closest('input, textarea, select, [contenteditable]')) return; e.preventDefault(); });";

fn open_window(app: &tauri::AppHandle) -> tauri::Result<()> {
    tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::default())
        .title("MediaHub")
        .inner_size(1100.0, 800.0)
        .min_inner_size(400.0, 300.0)
        .initialization_script_for_all_frames(NO_CONTEXT_MENU_SCRIPT)
        .build()
        .map(|_| ())
}
