//! A non-activating, click-through layered window. No hooks into the game.
use super::*;
use std::ptr::{null, null_mut};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*};

pub(super) fn run(pixels: Pixels, generation: u64) -> Result<(), String> {
    let m = crate::desktop::monitors().into_iter().next().ok_or("No display")?;
    let scale = (m.height as f32 / 1080.).clamp(1., 2.);
    let (w, h) = ((W * scale) as i32, (H * scale) as i32);
    let image = image::RgbaImage::from_raw(pixels.w as u32, pixels.h as u32, pixels.data).ok_or("Invalid popup")?;
    // The renderer supplies premultiplied BGRA, already in DIB byte order.
    let data = image::imageops::resize(&image, w as u32, h as u32, image::imageops::FilterType::Triangle);
    let dst = POINT { x: m.x + m.width as i32 - w - MARGIN, y: m.y + MARGIN };
    let size = SIZE { cx: w, cy: h };
    let origin = POINT::default();
    unsafe {
        let window = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT,
            crate::desktop::wide("STATIC").as_ptr(),
            null(),
            WS_POPUP,
            dst.x,
            dst.y,
            w,
            h,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        if window.is_null() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let dc = CreateCompatibleDC(null_mut());
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = null_mut();
        let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let result = (|| {
            if dc.is_null() || bmp.is_null() || bits.is_null() {
                return Err("Could not allocate popup".into());
            }
            std::ptr::copy_nonoverlapping(data.as_ptr(), bits.cast(), data.len());
            SelectObject(dc, bmp);
            let start = Instant::now();
            let mut visible = false;
            while GENERATION.load(Ordering::Relaxed) == generation && start.elapsed() < SHOW + FADE {
                let elapsed = start.elapsed();
                if !visible || elapsed >= SHOW {
                    let alpha = 1. - elapsed.saturating_sub(SHOW).as_secs_f32() / FADE.as_secs_f32();
                    let blend = BLENDFUNCTION {
                        BlendOp: AC_SRC_OVER as u8,
                        BlendFlags: 0,
                        SourceConstantAlpha: (alpha * 255.) as u8,
                        AlphaFormat: AC_SRC_ALPHA as u8,
                    };
                    if UpdateLayeredWindow(window, null_mut(), &dst, &size, dc, &origin, 0, &blend, ULW_ALPHA) == 0 {
                        return Err(std::io::Error::last_os_error().to_string());
                    }
                    if !visible {
                        ShowWindow(window, SW_SHOWNOACTIVATE);
                        visible = true;
                    }
                }
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&msg);
                }
                std::thread::sleep(Duration::from_millis(if elapsed < SHOW { 50 } else { 16 }));
            }
            Ok(())
        })();
        DestroyWindow(window);
        DeleteDC(dc);
        DeleteObject(bmp);
        result
    }
}
