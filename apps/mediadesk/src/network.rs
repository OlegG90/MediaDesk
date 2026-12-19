//! Network folders: signing in to them through Windows' own dialog, and how much
//! room they have. Windows keeps the password; it never comes here.

use std::path::{Component, Path, Prefix};
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_CANCELLED, ERROR_CONNECTION_UNAVAIL, ERROR_SUCCESS, HWND, WIN32_ERROR};
use windows::Win32::NetworkManagement::WNet::{
    WNetAddConnection3W, WNetGetConnectionW, CONNECT_INTERACTIVE, CONNECT_PROMPT, NETRESOURCEW, RESOURCETYPE_DISK,
};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

/// Asks for the name and password of the share `path` is in, over the window
/// `owner`. Returns false when the user cancels. Blocks until it ends.
pub(crate) fn sign_in(path: &Path, owner: Option<isize>) -> Result<bool, String> {
    let share = share_of(path).ok_or("not a network folder")?;
    let mut name: Vec<u16> = share.encode_utf16().chain([0]).collect();
    let resource = NETRESOURCEW { dwType: RESOURCETYPE_DISK, lpRemoteName: PWSTR(name.as_mut_ptr()), ..Default::default() };
    let owner = owner.map(|owner| HWND(owner as *mut _));
    // SAFETY: `name` outlives the call, which only reads it.
    let answer = unsafe {
        WNetAddConnection3W(owner, &resource, PCWSTR::null(), PCWSTR::null(), CONNECT_INTERACTIVE | CONNECT_PROMPT)
    };
    match answer {
        ERROR_SUCCESS => Ok(true),
        ERROR_CANCELLED => Ok(false),
        error => Err(windows::core::Error::from(error.to_hresult()).message()),
    }
}

/// The share a path is in, as `\\computer\share`.
fn share_of(path: &Path) -> Option<String> {
    let Some(Component::Prefix(prefix)) = path.components().next() else { return None };
    match prefix.kind() {
        Prefix::UNC(computer, share) | Prefix::VerbatimUNC(computer, share) => {
            Some(format!(r"\\{}\{}", computer.to_string_lossy(), share.to_string_lossy()))
        }
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => share_of(Path::new(&mapped_to(letter)?)),
        _ => None,
    }
}

/// The network folder a drive letter stands for.
fn mapped_to(letter: u8) -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut length = buffer.len() as u32;
    let drive = HSTRING::from(format!("{}:", letter as char));
    // SAFETY: `length` is the buffer's own.
    let answer: WIN32_ERROR = unsafe { WNetGetConnectionW(&drive, Some(PWSTR(buffer.as_mut_ptr())), &mut length) };
    let end = buffer.iter().position(|unit| *unit == 0)?;
    // A drive Windows remembers may not be connected yet.
    [ERROR_SUCCESS, ERROR_CONNECTION_UNAVAIL].contains(&answer).then(|| String::from_utf16_lossy(&buffer[..end]))
}

/// How many bytes the user can still put into the folder. Blocks while its
/// computer doesn't answer.
pub(crate) fn free_space(path: &Path) -> Option<u64> {
    let mut free = 0;
    // A network folder's name has to end in a backslash here.
    let path = path.join("");
    // SAFETY: the name and `free` outlive the call.
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(path.as_path()), Some(&mut free), None, None) }.ok().map(|()| free)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_share() {
        assert_eq!(share_of(Path::new(r"\\nas\films\new\a")).as_deref(), Some(r"\\nas\films"));
        assert_eq!(share_of(Path::new(r"\\?\UNC\nas\films")).as_deref(), Some(r"\\nas\films"));
        assert_eq!(share_of(Path::new("films")), None);
    }
}
