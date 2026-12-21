//! Copying, moving and deleting files the way Explorer does: Windows shows its own
//! progress, asks about files that are there already, and deletes to the
//! Recycle Bin where the folder has one.

use crate::open_with::on_com_thread;
use std::path::{Path, PathBuf};
use windows::core::HSTRING;
use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
use windows::Win32::System::Com::{CoCreateInstance, IBindCtx, CLSCTX_ALL};
use windows::Win32::UI::Shell::{
    FileOperation, COPYENGINE_E_USER_CANCELLED, IFileOperation, IFileOperationProgressSink, IShellItem, SHCreateItemFromParsingName,
    FOFX_ADDUNDORECORD, FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMMKDIR,
    FOF_WANTNUKEWARNING,
};

/// What the user asked for.
pub(crate) enum Operation {
    /// Copy the paths into this folder.
    CopyTo(PathBuf),
    /// Move the paths into this folder.
    MoveTo(PathBuf),
    Delete,
}

/// Runs the operation over `paths`, with `owner` as the window Windows' own
/// dialogs belong to. Returns false when the user stopped it or skipped a
/// file Windows asked about; other failures are errors. Blocks until it ends.
pub(crate) fn run(operation: Operation, paths: Vec<PathBuf>, owner: Option<isize>) -> Result<bool, String> {
    on_com_thread(move || {
        // SAFETY: plain COM calls on this thread's apartment; the items live until the operation ends.
        unsafe {
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            let flags = FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR | FOF_WANTNUKEWARNING | FOFX_ADDUNDORECORD;
            let flags = match operation {
                Operation::Delete => flags | FOFX_RECYCLEONDELETE | FOFX_EARLYFAILURE,
                Operation::CopyTo(_) | Operation::MoveTo(_) => flags,
            };
            op.SetOperationFlags(flags)?;
            if let Some(owner) = owner {
                op.SetOwnerWindow(HWND(owner as *mut _))?;
            }
            match &operation {
                Operation::CopyTo(folder) => {
                    let folder = item(folder)?;
                    for path in &paths {
                        op.CopyItem(&item(path)?, &folder, None, None::<&IFileOperationProgressSink>)?;
                    }
                }
                Operation::MoveTo(folder) => {
                    let folder = item(folder)?;
                    for path in &paths {
                        op.MoveItem(&item(path)?, &folder, None, None::<&IFileOperationProgressSink>)?;
                    }
                }
                Operation::Delete => {
                    for path in &paths {
                        op.DeleteItem(&item(path)?, None::<&IFileOperationProgressSink>)?;
                    }
                }
            }
            let performed = op.PerformOperations();
            if op.GetAnyOperationsAborted()?.as_bool() {
                return Ok(false);
            }
            match performed {
                Ok(()) => Ok(true),
                Err(e) if [COPYENGINE_E_USER_CANCELLED, ERROR_CANCELLED.to_hresult()].contains(&e.code()) => Ok(false),
                Err(e) => Err(e),
            }
        }
    })
}

/// The shell's item for a path.
fn item(path: &Path) -> windows::core::Result<IShellItem> {
    // The shell takes only `\` between the names.
    let path: PathBuf = path.components().collect();
    // SAFETY: the name outlives the call.
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None::<&IBindCtx>) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn moves_and_copies_files_and_folders() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        fs::create_dir_all(at("from/folder")).unwrap();
        fs::create_dir(at("to")).unwrap();
        for file in ["from/a.mkv", "from/b.mkv", "from/folder/c.mkv"] {
            fs::write(at(file), file).unwrap();
        }
        assert_eq!(run(Operation::MoveTo(at("to")), vec![at("from/a.mkv"), at("from/folder")], None), Ok(true));
        assert_eq!(run(Operation::CopyTo(at("to")), vec![at("from/b.mkv")], None), Ok(true));
        assert!(["to/a.mkv", "to/b.mkv", "to/folder/c.mkv", "from/b.mkv"].iter().all(|file| at(file).exists()));
        assert!(!at("from/a.mkv").exists() && !at("from/folder").exists());
        assert_eq!(fs::read(at("to/a.mkv")).unwrap(), b"from/a.mkv");
    }
}
