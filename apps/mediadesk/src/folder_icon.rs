//! Windows' own folder icon, for the folders in the list of files.

use crate::CmdResult;
use tauri::ipc::Response;
use windows::Win32::Graphics::Gdi::{
    BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDIBits, GetObjectW,
};
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY;
use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
use windows::Win32::UI::Shell::{
    SHFILEINFOW, SHGFI_SYSICONINDEX, SHGFI_USEFILEATTRIBUTES, SHGetFileInfoW, SHGetImageList, SHIL_EXTRALARGE, SHIL_JUMBO,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};
use windows::core::w;

/// The folder icon as square RGBA pixels: 256 px for `large`, else 48.
#[tauri::command]
pub(crate) fn folder_icon(large: bool) -> CmdResult<Response> {
    let list = if large { SHIL_JUMBO } else { SHIL_EXTRALARGE };
    // SAFETY: each call gets only buffers it fills in; the icon is freed here,
    // its bitmaps and the drawing context in `pixels`.
    unsafe {
        let mut info = SHFILEINFOW::default();
        let flags = SHGFI_SYSICONINDEX | SHGFI_USEFILEATTRIBUTES;
        let size = size_of::<SHFILEINFOW>() as u32;
        if SHGetFileInfoW(w!("folder"), FILE_ATTRIBUTE_DIRECTORY, Some(&mut info), size, flags) == 0 {
            return Err("Windows didn't give its folder icon.".into());
        }
        let images: IImageList = SHGetImageList(list as i32).map_err(|e| e.to_string())?;
        let icon = images.GetIcon(info.iIcon, ILD_TRANSPARENT.0).map_err(|e| e.to_string())?;
        let pixels = pixels(icon);
        let _ = DestroyIcon(icon);
        pixels.map(Response::new)
    }
}

/// The colours of `icon` as RGBA, top row first.
unsafe fn pixels(icon: HICON) -> CmdResult<Vec<u8>> {
    unsafe {
        let mut info = ICONINFO::default();
        GetIconInfo(icon, &mut info).map_err(|e| e.to_string())?;
        let mut bitmap = BITMAP::default();
        GetObjectW(info.hbmColor.into(), size_of::<BITMAP>() as i32, Some((&raw mut bitmap).cast()));
        let (width, height) = (bitmap.bmWidth, bitmap.bmHeight);
        let bmi_header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            // Negative: the rows come top first.
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let mut header = BITMAPINFO { bmiHeader: bmi_header, ..Default::default() };
        let mut bytes = vec![0u8; (width * height * 4).max(0) as usize];
        let dc = CreateCompatibleDC(None);
        let rows = GetDIBits(dc, info.hbmColor, 0, height as u32, Some(bytes.as_mut_ptr().cast()), &mut header, DIB_RGB_COLORS);
        let _ = DeleteDC(dc);
        let _ = DeleteObject(info.hbmColor.into());
        let _ = DeleteObject(info.hbmMask.into());
        if rows == 0 || width != height {
            return Err("The folder icon couldn't be read.".into());
        }
        // Windows gives blue first; an icon without any alpha is opaque.
        let opaque = bytes.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 0);
        for pixel in bytes.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
            if opaque {
                pixel[3] = 255;
            }
        }
        Ok(bytes)
    }
}
