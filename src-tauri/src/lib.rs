mod fingerprint;
mod library;
mod library_cmds;
mod media;
mod store;

pub(crate) type CmdResult<T> = Result<T, String>;

pub fn run() {
    tauri::Builder::default()
        .manage(library_cmds::Library::load(&store::cache_dir(&store::state_file()).join("library.json")))
        .manage(store::Store::load(&store::state_file()))
        .invoke_handler(tauri::generate_handler![
            library_cmds::sources,
            library_cmds::add_source,
            library_cmds::remove_source,
            library_cmds::rescan,
            library_cmds::entries,
        ])
        .setup(|app| {
            open_window(app.handle())?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running MediaHub");
}

fn open_window(app: &tauri::AppHandle) -> tauri::Result<()> {
    tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::default())
        .title("MediaHub")
        .inner_size(1100.0, 800.0)
        .min_inner_size(400.0, 300.0)
        .build()
        .map(|_| ())
}
