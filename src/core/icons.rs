//! Extracts small shell icons for Windows executables via SHGetFileInfoW and caches them.

use crate::core::winutil::to_wide;
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use std::cell::RefCell;
use std::collections::HashMap;
use std::mem::size_of;
use windows::core::PCWSTR;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits,
    GetObjectW, ReleaseDC,
};
use windows::Win32::UI::Shell::{SHFILEINFOW, SHGFI_ICON, SHGFI_SMALLICON, SHGetFileInfoW};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO};

const MAX_CACHE: usize = 256;

thread_local! {
    static ICON_CACHE: RefCell<HashMap<String, Option<Image>>> = RefCell::new(HashMap::new());
}

/// Returns a cached `slint::Image` for the given executable path, or `None` if unavailable.
pub fn get_exe_icon(path: &str) -> Option<Image> {
    if path.is_empty() {
        return None;
    }
    let key = path.to_ascii_lowercase();
    ICON_CACHE.with(|cache| {
        let mut map = cache.borrow_mut();
        if let Some(hit) = map.get(&key) {
            return hit.clone();
        }
        let extracted = extract_small_icon(path);
        if map.len() < MAX_CACHE {
            map.insert(key, extracted.clone());
        }
        extracted
    })
}

fn extract_small_icon(path: &str) -> Option<Image> {
    let wide = to_wide(path);
    unsafe {
        let mut shfi = SHFILEINFOW::default();
        let res = SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            Default::default(),
            Some(&mut shfi),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_SMALLICON,
        );
        if res == 0 || shfi.hIcon.is_invalid() {
            return None;
        }
        let img = hicon_to_image(shfi.hIcon);
        let _ = DestroyIcon(shfi.hIcon);
        img
    }
}

unsafe fn hicon_to_image(hicon: windows::Win32::UI::WindowsAndMessaging::HICON) -> Option<Image> {
    unsafe {
        let mut info = ICONINFO::default();
        if GetIconInfo(hicon, &mut info).is_err() {
            return None;
        }

        let mut bmp = BITMAP::default();
        let ok = !info.hbmColor.is_invalid()
            && GetObjectW(
                info.hbmColor.into(),
                size_of::<BITMAP>() as i32,
                Some(&mut bmp as *mut _ as *mut _),
            ) > 0;

        let img = if ok && bmp.bmWidth > 0 && bmp.bmHeight > 0 && bmp.bmWidth <= 64 && bmp.bmHeight <= 64 {
            let w = bmp.bmWidth as usize;
            let h = bmp.bmHeight as usize;
            let mut bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: bmp.bmWidth,
                    biHeight: -bmp.bmHeight, // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bgra = vec![0u8; w * h * 4];
            let hdc = GetDC(None);
            if hdc.is_invalid() {
                return None;
            }
            let lines = GetDIBits(
                hdc,
                info.hbmColor,
                0,
                h as u32,
                Some(bgra.as_mut_ptr() as *mut _),
                &mut bmi,
                DIB_RGB_COLORS,
            );
            let _ = ReleaseDC(None, hdc);

            if lines > 0 {
                let mut buf = SharedPixelBuffer::<Rgba8Pixel>::new(w as u32, h as u32);
                let out = buf.make_mut_bytes();
                let mut has_alpha = false;
                for px in bgra.chunks_exact(4) {
                    if px[3] != 0 {
                        has_alpha = true;
                        break;
                    }
                }
                for (src, dst) in bgra.chunks_exact(4).zip(out.chunks_exact_mut(4)) {
                    dst[0] = src[2]; // R
                    dst[1] = src[1]; // G
                    dst[2] = src[0]; // B
                    dst[3] = if has_alpha { src[3] } else { 255 };
                }
                Some(Image::from_rgba8(buf))
            } else {
                None
            }
        } else {
            None
        };

        if !info.hbmColor.is_invalid() {
            let _ = DeleteObject(info.hbmColor.into());
        }
        if !info.hbmMask.is_invalid() {
            let _ = DeleteObject(info.hbmMask.into());
        }
        img
    }
}
