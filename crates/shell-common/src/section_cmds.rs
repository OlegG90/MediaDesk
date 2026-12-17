//! Commands that open a section here, when no other app has it.

use crate::{CmdResult, QUIT};
use media_core::lock::{Holder, LockError};
use media_core::media::MediaType;
use media_core::section::Sections;
use std::process::Command;
use std::time::{Duration, Instant};
use tauri::State;

/// How long an app may take to close after it was asked to.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(10);
const CHECK_INTERVAL: Duration = Duration::from_millis(100);

/// Opens the section, unless another app has it: then returns its name.
#[tauri::command(async)]
pub fn open_section(sections: State<Sections>, media_type: MediaType) -> CmdResult<Option<String>> {
    holder_of(sections.open(media_type))
}

/// Closes the app that has the section, and opens the section here.
#[tauri::command(async)]
pub async fn take_over_section(sections: State<'_, Sections>, media_type: MediaType) -> CmdResult<()> {
    take_over(|| sections.open(media_type)).await
}

/// What opening a library came to: the app that has it, if another one does.
pub fn holder_of(opened: Result<(), LockError>) -> CmdResult<Option<String>> {
    match opened {
        Ok(()) => Ok(None),
        Err(LockError::Held(holder)) => Ok(Some(name(holder.as_ref()))),
        Err(LockError::Failed(error)) => Err(error.to_string()),
    }
}

/// Closes the app that has a library, and opens it here with `open`.
pub async fn take_over(open: impl Fn() -> Result<(), LockError>) -> CmdResult<()> {
    let start = Instant::now();
    let mut asked: Option<Holder> = None;
    loop {
        let holder = match open() {
            Ok(()) => return Ok(()),
            Err(LockError::Held(holder)) => holder,
            Err(LockError::Failed(error)) => return Err(error.to_string()),
        };
        if start.elapsed() > CLOSE_TIMEOUT {
            return Err(format!("{} did not close. Close it yourself, then try again.", name(holder.as_ref())));
        }
        if holder.is_some() && holder != asked {
            if let Some(Holder { app, exe }) = &holder {
                Command::new(exe).arg(QUIT).spawn().map_err(|e| format!("{app}: {e}"))?;
            }
            asked = holder;
        }
        tokio::time::sleep(CHECK_INTERVAL).await;
    }
}

fn name(holder: Option<&Holder>) -> String {
    holder.map_or_else(|| "Another app".into(), |holder| holder.app.clone())
}
