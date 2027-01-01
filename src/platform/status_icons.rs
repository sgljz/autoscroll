//! 状态图标：运行 = 彩色 + 绿点，停止 = 灰度 + 灰色方块。
//! 桌面悬浮图标、任务栏、托盘共用同一套，保证三处状态一致（对应原 C# 版 StatusIcons）。

use std::collections::HashMap;
use std::ptr::null_mut;
use std::sync::{Mutex, OnceLock};

use windows_sys::Win32::Graphics::GdiPlus::{
    ColorAdjustTypeDefault, ColorMatrix, ColorMatrixFlagsDefault, GdipCreateBitmapFromHICON,
    GdipCreateBitmapFromScan0, GdipCreateHICONFromBitmap, GdipCreateImageAttributes,
    GdipCreateSolidFill, GdipDeleteBrush, GdipDeleteGraphics, GdipDisposeImage,
    GdipDrawImageRectI, GdipDrawImageRectRectI, GdipFillEllipseI, GdipFillRectangleI,
    GdipGetImageGraphicsContext, GdipGetImageHeight, GdipGetImageWidth, GdipGraphicsClear,
    GdipSetImageAttributesColorMatrix, GdipSetSmoothingMode, GpBitmap, GpBrush, GpGraphics,
    GpImage, GpImageAttributes, GpSolidFill, SmoothingModeAntiAlias, UnitPixel,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, PrivateExtractIconsW, HICON};

use crate::platform::icon::load_app_icon;
use crate::platform::wide;

/// PixelFormat32bppARGB（windows-sys 未导出该常量）
const PIXEL_FORMAT_32BPP_ARGB: i32 = 0x0026_200A;

type Cache = HashMap<(bool, i32), isize>;

fn cache() -> &'static Mutex<Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

const fn argb(r: u8, g: u8, b: u8) -> u32 {
    0xFF00_0000 | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

const WHITE: u32 = argb(255, 255, 255);
const GREEN: u32 = argb(22, 163, 74);
const ACCENT: u32 = argb(37, 99, 235);
const GRAY_SQUARE: u32 = argb(120, 126, 138);

pub fn get(running: bool, size: i32) -> HICON {
    let size = clamp(size);
    let mut guard = cache().lock().unwrap();
    if let Some(&v) = guard.get(&(running, size)) {
        return v as HICON;
    }
    let icon = build_icon(running, size);
    guard.insert((running, size), icon as isize);
    icon
}

/// 释放全部缓存图标（对应 C# StatusIcons.Dispose）
pub fn dispose() {
    let mut guard = cache().lock().unwrap();
    for (_, v) in guard.drain() {
        let h = v as HICON;
        if !h.is_null() {
            unsafe {
                DestroyIcon(h);
            }
        }
    }
}

fn clamp(size: i32) -> i32 {
    size.clamp(12, 256)
}

unsafe fn new_canvas(size: i32) -> (*mut GpBitmap, *mut GpGraphics) {
    let mut bmp: *mut GpBitmap = null_mut();
    if GdipCreateBitmapFromScan0(size, size, 0, PIXEL_FORMAT_32BPP_ARGB, std::ptr::null(), &mut bmp) != 0
        || bmp.is_null()
    {
        return (null_mut(), null_mut());
    }
    let mut g: *mut GpGraphics = null_mut();
    if GdipGetImageGraphicsContext(bmp as *mut GpImage, &mut g) != 0 || g.is_null() {
        GdipDisposeImage(bmp as *mut GpImage);
        return (null_mut(), null_mut());
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipGraphicsClear(g, 0x0000_0000);
    (bmp, g)
}

unsafe fn fill_ellipse(g: *mut GpGraphics, x: i32, y: i32, w: i32, h: i32, color: u32) {
    let mut brush: *mut GpSolidFill = null_mut();
    if GdipCreateSolidFill(color, &mut brush) == 0 && !brush.is_null() {
        GdipFillEllipseI(g, brush as *mut GpBrush, x, y, w, h);
        GdipDeleteBrush(brush as *mut GpBrush);
    }
}

unsafe fn fill_rect(g: *mut GpGraphics, x: i32, y: i32, w: i32, h: i32, color: u32) {
    let mut brush: *mut GpSolidFill = null_mut();
    if GdipCreateSolidFill(color, &mut brush) == 0 && !brush.is_null() {
        GdipFillRectangleI(g, brush as *mut GpBrush, x, y, w, h);
        GdipDeleteBrush(brush as *mut GpBrush);
    }
}

/// 从 exe 的图标资源里按目标尺寸取图，避免把 32x32 放大发虚；
/// 取不到时退到内嵌 app.ico，再不行画占位圆。
unsafe fn load_base_bitmap(size: i32) -> *mut GpBitmap {
    if let Ok(exe) = std::env::current_exe() {
        let w = wide(&exe.to_string_lossy());
        let mut hicon: HICON = null_mut();
        let mut id: u32 = 0;
        let n = PrivateExtractIconsW(w.as_ptr(), 0, size, size, &mut hicon, &mut id, 1, 0);
        if n > 0 && !hicon.is_null() {
            let mut bmp: *mut GpBitmap = null_mut();
            let st = GdipCreateBitmapFromHICON(hicon, &mut bmp);
            DestroyIcon(hicon);
            if st == 0 && !bmp.is_null() {
                return bmp;
            }
        }
    }

    let hicon = load_app_icon(size);
    if !hicon.is_null() {
        let mut bmp: *mut GpBitmap = null_mut();
        let st = GdipCreateBitmapFromHICON(hicon, &mut bmp);
        DestroyIcon(hicon);
        if st == 0 && !bmp.is_null() {
            return bmp;
        }
    }

    let (bmp, g) = new_canvas(size);
    if g.is_null() {
        return bmp;
    }
    fill_ellipse(g, 0, 0, size, size, ACCENT);
    fill_ellipse(g, size / 4, size / 4, size / 2, size / 2, WHITE);
    GdipDeleteGraphics(g);
    bmp
}

fn build_icon(running: bool, size: i32) -> HICON {
    unsafe {
        let (bmp, g) = new_canvas(size);
        if bmp.is_null() || g.is_null() {
            if !bmp.is_null() {
                GdipDisposeImage(bmp as *mut GpImage);
            }
            return null_mut();
        }

        let base = load_base_bitmap(size);
        if !base.is_null() {
            if running {
                GdipDrawImageRectI(g, base as *mut GpImage, 0, 0, size, size);

                let d = std::cmp::max(6, (size as f64 * 0.38).round() as i32);
                let x = size - d - 1;
                let y = size - d - 1;
                fill_ellipse(g, x - 1, y - 1, d + 2, d + 2, WHITE);
                fill_ellipse(g, x, y, d, d, GREEN);
            } else {
                // 灰度 + 半透明：与原 C# 版 ColorMatrix 完全一致
                let mut attr: *mut GpImageAttributes = null_mut();
                if GdipCreateImageAttributes(&mut attr) == 0 && !attr.is_null() {
                    let mut m = ColorMatrix { m: [0.0f32; 25] };
                    let rows: [[f32; 5]; 5] = [
                        [0.30, 0.30, 0.30, 0.0, 0.0],
                        [0.59, 0.59, 0.59, 0.0, 0.0],
                        [0.11, 0.11, 0.11, 0.0, 0.0],
                        [0.0, 0.0, 0.0, 0.80, 0.0],
                        [0.0, 0.0, 0.0, 0.0, 1.0],
                    ];
                    for (r, row) in rows.iter().enumerate() {
                        for (c, v) in row.iter().enumerate() {
                            m.m[r * 5 + c] = *v;
                        }
                    }
                    GdipSetImageAttributesColorMatrix(
                        attr,
                        ColorAdjustTypeDefault,
                        1,
                        &m,
                        std::ptr::null(),
                        ColorMatrixFlagsDefault,
                    );

                    let mut bw: u32 = 0;
                    let mut bh: u32 = 0;
                    GdipGetImageWidth(base as *mut GpImage, &mut bw);
                    GdipGetImageHeight(base as *mut GpImage, &mut bh);
                    if bw == 0 || bh == 0 {
                        bw = size as u32;
                        bh = size as u32;
                    }
                    GdipDrawImageRectRectI(
                        g,
                        base as *mut GpImage,
                        0,
                        0,
                        size,
                        size,
                        0,
                        0,
                        bw as i32,
                        bh as i32,
                        UnitPixel,
                        attr,
                        0,
                        null_mut(),
                    );
                    windows_sys::Win32::Graphics::GdiPlus::GdipDisposeImageAttributes(attr);
                } else {
                    GdipDrawImageRectI(g, base as *mut GpImage, 0, 0, size, size);
                }

                let d = std::cmp::max(6, (size as f64 * 0.34).round() as i32);
                let x = size - d - 1;
                let y = size - d - 1;
                fill_rect(g, x - 1, y - 1, d + 2, d + 2, WHITE);
                fill_rect(g, x, y, d, d, GRAY_SQUARE);
            }
            GdipDisposeImage(base as *mut GpImage);
        }

        GdipDeleteGraphics(g);

        let mut hicon: HICON = null_mut();
        if GdipCreateHICONFromBitmap(bmp, &mut hicon) != 0 {
            hicon = null_mut();
        }
        GdipDisposeImage(bmp as *mut GpImage);
        hicon
    }
}
