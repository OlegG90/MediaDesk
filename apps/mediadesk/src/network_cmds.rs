//! Commands for network folders.

use crate::{network, window, CmdResult};
use media_core::desk::Desk;
use media_core::library::{is_network, Source, State as Reach};
use media_core::scanner;
use std::path::{Path, PathBuf};
use tauri::async_runtime::spawn_blocking;
use tauri::{AppHandle, State};

/// Adds a network folder, with Windows asking for the name and password if it
/// needs them. Returns false when the user cancels that.
#[tauri::command(async)]
pub(crate) async fn add_network_folder(
    app: AppHandle,
    desk: State<'_, Desk>,
    address: String,
    name: String,
) -> CmdResult<bool> {
    let path = folder_at(&address)?;
    // One that can't be opened isn't added: more likely a slip in the address
    // than a computer that is off.
    if !open(&app, &path).await? {
        return Ok(false);
    }
    let name = Some(name.trim().to_string()).filter(|name| !name.is_empty());
    scanner::add(&desk, Source { path, name, ..Source::default() }).await?;
    Ok(true)
}

/// Opens the folder, with Windows asking for the name and password if it needs
/// them. Returns false when the user cancels that.
pub(crate) async fn open(app: &AppHandle, path: &Path) -> CmdResult<bool> {
    let mut status = scanner::probe(path.into()).await;
    if status.sign_in {
        if !ask_to_sign_in(app, path.into()).await? {
            return Ok(false);
        }
        status = scanner::probe(path.into()).await;
    }
    match status.state {
        Reach::Unavailable => Err(format!("{} can't be opened: {}", path.display(), status.reason.unwrap_or_default())),
        _ => Ok(true),
    }
}

/// The whole path in an address as people write it.
pub(crate) fn path_at(address: &str) -> Option<PathBuf> {
    let address = address.trim().replace('/', r"\");
    let address = address.trim_end_matches('\\');
    // `Z:` alone would be the folder last used on that drive.
    let path = PathBuf::from(if address.ends_with(':') { format!(r"{address}\") } else { address.into() });
    path.is_absolute().then_some(path)
}

/// The network folder at an address.
fn folder_at(address: &str) -> CmdResult<PathBuf> {
    let path = path_at(address).filter(|path| is_network(path));
    path.ok_or_else(|| r"A network folder has an address like \\computer\folder.".into())
}

/// Signs in to the folder `id`. Returns false when the user cancels.
#[tauri::command(async)]
pub(crate) async fn sign_in(app: AppHandle, desk: State<'_, Desk>, id: String) -> CmdResult<bool> {
    let path = desk.path_of(&id)?;
    if !ask_to_sign_in(&app, path.clone()).await? {
        return Ok(false);
    }
    // Other folders of that computer may be open now too.
    scanner::rescan(&desk).await?;
    if desk.store.read(|s| s.sources.iter().any(|source| source.id == id && source.status.sign_in)) {
        return Err(format!("{} isn't open to that account.", path.display()));
    }
    Ok(true)
}

/// Shows Windows' dialog for the name and password.
async fn ask_to_sign_in(app: &AppHandle, path: PathBuf) -> CmdResult<bool> {
    let owner = window::handle(app);
    spawn_blocking(move || network::sign_in(&path, owner)).await.map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_addresses_of_network_folders_only() {
        for address in [r" \\nas\films\ ", "//nas/films"] {
            assert_eq!(folder_at(address), Ok(PathBuf::from(r"\\nas\films")));
        }
        for address in ["", r"\\nas", r"C:\films", "Z:films", "films"] {
            assert!(folder_at(address).is_err(), "{address}");
        }
    }
}
