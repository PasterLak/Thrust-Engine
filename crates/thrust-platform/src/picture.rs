#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::ffi::c_void;

    const BACKGROUND_BRUSH: i32 = -10;
    const BLACK_BRUSH: i32 = 4;
    const BIT_FIELDS: u32 = 3;
    const BLACKNESS: u32 = 0x42;

    #[repr(C)]
    struct Bitmap {
        bytes: u32,
        width: i32,
        height: i32,
        planes: u16,
        bits: u16,
        compression: u32,
        image_bytes: u32,
        density: [i32; 2],
        colors: [u32; 2],
        masks: [u32; 3],
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetDC(window: *mut c_void) -> *mut c_void;
        fn ReleaseDC(window: *mut c_void, context: *mut c_void) -> i32;
        #[cfg_attr(target_pointer_width = "32", link_name = "SetClassLongW")]
        fn SetClassLongPtrW(window: *mut c_void, index: i32, value: isize) -> usize;
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn GetStockObject(index: i32) -> *mut c_void;
        fn PatBlt(context: *mut c_void, x: i32, y: i32, width: i32, height: i32, operation: u32) -> i32;
        fn SetDIBitsToDevice(
            context: *mut c_void,
            x: i32,
            y: i32,
            width: u32,
            height: u32,
            source_x: i32,
            source_y: i32,
            first_line: u32,
            lines: u32,
            pixels: *const c_void,
            bitmap: *const Bitmap,
            usage: u32,
        ) -> i32;
    }

    fn raw(window: &impl HasWindowHandle) -> Option<*mut c_void> {
        match window.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as *mut c_void),
            _ => None,
        }
    }

    pub fn blacken(window: &impl HasWindowHandle) {
        if let Some(window) = raw(window) {
            unsafe { SetClassLongPtrW(window, BACKGROUND_BRUSH, GetStockObject(BLACK_BRUSH) as isize) };
        }
    }

    pub fn show(window: &impl HasWindowHandle, outer: [u32; 2], pixels: &[u32], size: [u32; 2]) {
        let [width, height] = size.map(|side| side as i32);
        let whole = size[0] as usize * size[1] as usize;
        let Some(window) = raw(window).filter(|_| whole > 0 && pixels.len() == whole) else {
            return;
        };
        let [right, bottom] = outer.map(|side| side as i32);
        let [left, top] = [(right - width) / 2, (bottom - height) / 2];
        let bitmap = Bitmap {
            bytes: 40,
            width,
            height: -height,
            planes: 1,
            bits: 32,
            compression: BIT_FIELDS,
            image_bytes: 0,
            density: [0; 2],
            colors: [0; 2],
            masks: [0xff, 0xff00, 0xff_0000],
        };
        let borders = [
            [0, 0, right, top],
            [0, top + height, right, bottom - top - height],
            [0, top, left, height],
            [left + width, top, right - left - width, height],
        ];
        let data = pixels.as_ptr().cast();
        unsafe {
            let context = GetDC(window);
            if context.is_null() {
                return;
            }
            for [x, y, wide, high] in borders {
                if wide > 0 && high > 0 {
                    PatBlt(context, x, y, wide, high, BLACKNESS);
                }
            }
            SetDIBitsToDevice(
                context, left, top, size[0], size[1], 0, 0, 0, size[1], data, &bitmap, 0,
            );
            ReleaseDC(window, context);
        }
    }
}

#[cfg(not(windows))]
mod system {
    pub fn show<W>(_: &W, _: [u32; 2], _: &[u32], _: [u32; 2]) {}
}

pub(crate) use system::*;
