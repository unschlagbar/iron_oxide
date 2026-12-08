use winit::window::Window;

use super::formats::RGBA;

/// Sets the colour Windows fills newly exposed parts of the window with
/// during a live resize, before the next frame is presented there. Give it
/// the colour the frame draws at the window's right and bottom edges, so a
/// resize shows no flash. Other platforms show nothing the application did
/// not present, so it does nothing there.
pub fn set_window_background(window: &Window, color: RGBA) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::{
            Graphics::Gdi::{CreateSolidBrush, DeleteObject},
            UI::WindowsAndMessaging::{GCLP_HBRBACKGROUND, SetClassLongPtrW},
        };
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

        let Ok(handle) = window.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(handle) = handle.as_raw() else {
            return;
        };
        // COLORREF is 0x00BBGGRR.
        let color_ref = color.r as u32 | (color.g as u32) << 8 | (color.b as u32) << 16;
        // The brush belongs to the window class from here on; the one it
        // replaces is ours to delete.
        unsafe {
            let brush = CreateSolidBrush(color_ref);
            let old = SetClassLongPtrW(handle.hwnd.get() as _, GCLP_HBRBACKGROUND, brush as _);
            if old != 0 {
                DeleteObject(old as _);
            }
        }
    }
    #[cfg(not(windows))]
    let _ = (window, color);
}
