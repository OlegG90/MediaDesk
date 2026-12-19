//! Commands of the Catalogs page: the network folders.

use crate::{network, window, CmdResult};
use media_core::desk::Desk;
use media_core::library::{is_network, Source, State as Reach, Status};
use media_core::scanner;
use std::path::PathBuf;
use std::time::Duration;
use tauri::async_runtime::spawn_blocking;
use tauri::{AppHandle, State};
use tokio::time::timeout;

/// How long a folder's computer may take to say how much room there is.
const SPACE_TIMEOUT: Duration = Duration::from_secs(10);

/// Adds a network folder, with Windows asking for the name and password if it
/// needs them. Returns false when the user cancels that.
#[tauri::command(async)]
pub(crate) async fn add_network_folder(
    app: AppHandle,
    desk: State<'_, Desk>,
    address: String,
    name: String,
    hidden: bool,
) -> CmdResult<bool> {
    let path = folder_at(&address)?;
    let mut status = scanner::probe(path.clone()).await;
    if status.sign_in {
        if !ask_to_sign_in(&app, path.clone()).await? {
            return Ok(false);
        }
        status = scanner::probe(path.clone()).await;
    }
    if let Status { state: Reach::Unavailable, reason, .. } = status {
        // Not added: more likely a slip in the address than a computer that is off.
        return Err(format!("{} can't be opened: {}", path.display(), reason.unwrap_or_default()));
    }
    let name = Some(name.trim().to_string()).filter(|name| !name.is_empty());
    scanner::add(&desk, Source { path, name, hidden, ..Source::default() }).await?;
    Ok(true)
}

/// The network folder at an address as people write it.
fn folder_at(address: &str) -> CmdResult<PathBuf> {
    let address = address.trim().replace('/', r"\");
    let address = address.trim_end_matches('\\');
    // `Z:` alone would be the folder last used on that drive.
    let path = PathBuf::from(if address.ends_with(':') { format!(r"{address}\") } else { address.into() });
    if !path.is_absolute() || !is_network(&path) {
        return Err(r"A network folder has an address like \\computer\folder.".into());
    }
    Ok(path)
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
    if scanner::probe(path.clone()).await.sign_in {
        return Err(format!("{} isn't open to that account.", path.display()));
    }
    Ok(true)
}

/// Shows Windows' dialog for the name and password.
async fn ask_to_sign_in(app: &AppHandle, path: PathBuf) -> CmdResult<bool> {
    let owner = window::handle(app);
    spawn_blocking(move || network::sign_in(&path, owner)).await.map_err(|e| e.to_string())?
}

/// Shows a folder in Media or keeps it out.
#[tauri::command(async)]
pub(crate) async fn set_hidden(desk: State<'_, Desk>, id: String, hidden: bool) -> CmdResult<()> {
    scanner::set_hidden(&desk, &id, hidden).await.map(|_| ())
}

/// The room left in a folder, in bytes; `None` when it can't be told.
#[tauri::command(async)]
pub(crate) async fn free_space(desk: State<'_, Desk>, id: String) -> CmdResult<Option<u64>> {
    let path = desk.path_of(&id)?;
    let asked = timeout(SPACE_TIMEOUT, spawn_blocking(move || network::free_space(&path))).await;
    Ok(asked.ok().and_then(Result::ok).flatten())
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
