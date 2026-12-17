//! "Open with": the apps Windows knows for a kind of file.

use serde::Serialize;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::System::Com::{
    CoInitializeEx, CoTaskMemFree, CoUninitialize, IBindCtx, IDataObject, COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Shell::{
    BHID_DataObject, IAssocHandler, IShellItem, SHAssocEnumHandlers, SHCreateItemFromParsingName,
    SHOpenWithDialog, ASSOC_FILTER_RECOMMENDED, OAIF_ALLOW_REGISTRATION, OAIF_EXEC, OPENASINFO,
};

/// An app that is registered for a file's extension.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct App {
    /// What Windows tells the app by, usually its path. An update may change it.
    pub id: String,
    pub name: String,
}

/// The file's extension in small letters; empty when it has none.
pub fn extension(path: &Path) -> String {
    path.extension().map(|ext| ext.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// The apps Windows recommends for the file. Blocks; call it off the UI thread.
pub fn apps(path: &Path) -> Result<Vec<App>, String> {
    let extension = extension(path);
    on_com_thread(move || {
        let mut apps: Vec<App> = Vec::new();
        for handler in handlers(&extension)? {
            // A broken registration must not hide the others.
            let Ok(app) = describe(&handler) else { continue };
            if !apps.contains(&app) {
                apps.push(app);
            }
        }
        Ok(apps)
    })
}

/// Opens the file in one of its `apps`, by id, and returns the app. Blocks.
pub fn open(path: &Path, id: String) -> Result<App, String> {
    let (extension, path) = (extension(path), path.to_path_buf());
    let found = on_com_thread(move || {
        for handler in handlers(&extension)? {
            let Ok(app) = describe(&handler) else { continue };
            if app.id != id {
                continue;
            }
            let name = HSTRING::from(path.as_os_str());
            // SAFETY: `name` outlives the call, and the interfaces stay on this thread.
            unsafe {
                let item: IShellItem = SHCreateItemFromParsingName(&name, None::<&IBindCtx>)?;
                let data: IDataObject = item.BindToHandler(None::<&IBindCtx>, &BHID_DataObject)?;
                handler.Invoke(&data)?;
            }
            return Ok(Some(app));
        }
        Ok(None)
    })?;
    found.ok_or_else(|| "the app is gone".into())
}

/// Shows Windows' own dialog to choose an app for the file. Returns whether
/// one was chosen. Blocks.
pub fn choose(path: &Path) -> Result<bool, String> {
    let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    on_com_thread(move || {
        let info = OPENASINFO {
            pcszFile: PCWSTR(name.as_ptr()),
            pcszClass: PCWSTR::null(),
            oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_EXEC,
        };
        // SAFETY: `info` and the name it points to outlive the call.
        match unsafe { SHOpenWithDialog(None, &info) } {
            Err(e) if e.code() == windows::Win32::Foundation::ERROR_CANCELLED.to_hresult() => Ok(false),
            result => result.map(|()| true),
        }
    })
}

fn describe(handler: &IAssocHandler) -> windows::core::Result<App> {
    // SAFETY: plain calls on a live interface; `text` frees what they return.
    unsafe { Ok(App { id: text(handler.GetName()?), name: text(handler.GetUIName()?) }) }
}

fn handlers(extension: &str) -> windows::core::Result<Vec<IAssocHandler>> {
    let mut all = Vec::new();
    if extension.is_empty() {
        return Ok(all);
    }
    let extension = HSTRING::from(format!(".{extension}"));
    // SAFETY: `extension` outlives the call; `next` holds one handler at a time.
    unsafe {
        let list = SHAssocEnumHandlers(&extension, ASSOC_FILTER_RECOMMENDED)?;
        loop {
            let mut next = [None];
            // The end of the list is a success too, with nothing in it.
            if list.Next(&mut next, None).is_err() {
                return Ok(all);
            }
            let [Some(handler)] = next else { return Ok(all) };
            all.push(handler);
        }
    }
}

/// Takes over a string the shell allocated.
fn text(value: PWSTR) -> String {
    // SAFETY: the shell returned a NUL-terminated string that is ours to free.
    unsafe {
        let text = value.to_string().unwrap_or_default();
        CoTaskMemFree(Some(value.as_ptr().cast()));
        text
    }
}

/// Runs `f` on a thread of its own: the shell wants a single-threaded
/// apartment, and a pooled thread may already be in another kind.
pub(crate) fn on_com_thread<T: Send + 'static>(
    f: impl FnOnce() -> windows::core::Result<T> + Send + 'static,
) -> Result<T, String> {
    let thread = std::thread::spawn(move || {
        // SAFETY: paired with the call below, after `f` has dropped its interfaces.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok()?;
        let result = f();
        unsafe { CoUninitialize() };
        result
    });
    thread.join().map_err(|_| "the shell call crashed".to_string())?.map_err(|e| e.message())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_the_apps_for_text_files() {
        let apps = apps(Path::new("note.TXT")).unwrap();
        assert!(apps.iter().all(|app| !app.id.is_empty() && !app.name.is_empty()));
        assert!(!apps.is_empty());
        assert!(super::apps(Path::new("noext")).unwrap().is_empty());
    }
}
