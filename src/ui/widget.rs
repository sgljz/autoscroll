//! 桌面悬浮图标：置顶小窗，显示运行状态，单击开始/停止，可拖动，右键菜单。
//! 用 WS_EX_NOACTIVATE，点击时不抢走当前窗口的焦点，注入才能继续作用在原窗口。
//! 对应原 C# 版 DesktopIconForm。

use std::mem::size_of;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering::SeqCst};

use windows_sys::Win32::Foundation as fnd;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi as gdi;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls as ctl;
use windows_sys::Win32::UI::Input::KeyboardAndMouse as kb;
use windows_sys::Win32::UI::WindowsAndMessaging as wm;

use crate::platform;
use crate::platform::status_icons;
use crate::ui::paint;
use crate::ui::palette as pal;

/// 悬浮图标通知主窗口的自定义消息
pub const WM_WIDGET_TOGGLE: u32 = wm::WM_APP + 10;
pub const WM_WIDGET_SHOW_MAIN: u32 = wm::WM_APP + 11;
pub const WM_WIDGET_HIDE: u32 = wm::WM_APP + 12;
pub const WM_WIDGET_EXIT: u32 = wm::WM_APP + 13;
pub const WM_WIDGET_MOVED: u32 = wm::WM_APP + 14;

/// 鼠标消息 wParam 里的左键按下标志（MK_LBUTTON）
const MK_LBUTTON: u32 = 0x0001;

const MENU_START: usize = 2001;
const MENU_STOP: usize = 2002;
const MENU_SHOW_MAIN: usize = 2003;
const MENU_HIDE: usize = 2004;
const MENU_EXIT: usize = 2005;

static CLASS_REGISTERED: AtomicBool = AtomicBool::new(false);
static WIDGET_PTR: AtomicPtr<WidgetState> = AtomicPtr::new(null_mut());

struct WidgetState {
    hwnd: HWND,
    main_hwnd: HWND,
    hinstance: fnd::HINSTANCE,
    size: i32,
    radius: i32,
    border: i32,
    margin: i32,
    running: bool,
    hover: bool,
    dragging: bool,
    moved: bool,
    grab_dx: i32,
    grab_dy: i32,
    tip: HWND,
    hbrush_bg: gdi::HBRUSH,
}

impl WidgetState {
    fn update_region(&self) {
        unsafe {
            let rgn = gdi::CreateRoundRectRgn(
                0,
                0,
                self.size + 1,
                self.size + 1,
                self.radius * 2,
                self.radius * 2,
            );
            if !rgn.is_null() {
                // 成功后系统接管 rgn 的所有权
                gdi::SetWindowRgn(self.hwnd, rgn, 1);
            }
        }
    }

    fn invalidate(&self) {
        unsafe {
            gdi::InvalidateRect(self.hwnd, null(), 0);
        }
    }

    fn set_position(&self, x: i32, y: i32) {
        unsafe {
            wm::SetWindowPos(
                self.hwnd,
                null_mut(),
                x,
                y,
                0,
                0,
                wm::SWP_NOSIZE | wm::SWP_NOZORDER | wm::SWP_NOACTIVATE,
            );
        }
    }

    fn window_rect(&self) -> RECT {
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        unsafe {
            wm::GetWindowRect(self.hwnd, &mut rc);
        }
        rc
    }

    fn place_default(&self) {
        let wa = platform::primary_work_area();
        self.set_position(wa.right - self.size - self.margin, wa.bottom - self.size - self.margin);
    }

    fn ensure_on_screen(&self) {
        let rc = self.window_rect();
        let wa = platform::work_area_for_rect(&rc);
        let mut x = rc.left;
        let mut y = rc.top;
        let w = rc.right - rc.left;
        let h = rc.bottom - rc.top;

        if x < wa.left {
            x = wa.left;
        }
        if y < wa.top {
            y = wa.top;
        }
        if x + w > wa.right {
            x = wa.right - w;
        }
        if y + h > wa.bottom {
            y = wa.bottom - h;
        }
        if x != rc.left || y != rc.top {
            self.set_position(x, y);
        }
    }

    fn set_running(&mut self, running: bool) {
        self.running = running;
        unsafe {
            set_tooltip_text(self, &widget_tooltip(running));
        }
        self.invalidate();
    }

    fn on_paint(&self) {
        unsafe {
            let mut ps: gdi::PAINTSTRUCT = std::mem::zeroed();
            let hdc = gdi::BeginPaint(self.hwnd, &mut ps);
            if hdc.is_null() {
                gdi::EndPaint(self.hwnd, &ps);
                return;
            }

            let mut cr = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            wm::GetClientRect(self.hwnd, &mut cr);
            let w = cr.right;
            let h = cr.bottom;

            let mem = gdi::CreateCompatibleDC(hdc);
            let bmp = gdi::CreateCompatibleBitmap(hdc, w, h);
            let old_bmp = gdi::SelectObject(mem, bmp as gdi::HGDIOBJ);

            gdi::FillRect(mem, &cr, self.hbrush_bg);

            let gp = paint::gp_from_hdc(mem);

            // 对应 C#: Rectangle(inset, inset, Width - inset*2 - 1, Height - inset*2 - 1)
            let inset = std::cmp::max(1, self.border / 2 + 1);
            let r = RECT {
                left: inset,
                top: inset,
                right: inset + (w - inset * 2 - 1) - 1,
                bottom: inset + (h - inset * 2 - 1) - 1,
            };
            let fill = if self.hover { pal::WHITE } else { pal::WIDGET_BG };
            let border_color = if self.running {
                pal::GREEN
            } else {
                pal::WIDGET_BORDER_IDLE
            };
            paint::round_rect_ex(
                gp,
                &r,
                self.radius,
                Some(pal::argb(fill)),
                Some((pal::argb(border_color), self.border as f32)),
            );
            paint::gp_delete(gp);

            let pad = (w as f64 * 0.19).round() as i32;
            let side = w - pad * 2;
            let hicon = status_icons::get(self.running, std::cmp::max(16, side));
            if !hicon.is_null() {
                wm::DrawIconEx(mem, pad, pad, hicon, side, side, 0, null_mut(), wm::DI_NORMAL);
            }

            gdi::BitBlt(hdc, 0, 0, w, h, mem, 0, 0, gdi::SRCCOPY);
            gdi::SelectObject(mem, old_bmp);
            gdi::DeleteObject(bmp as gdi::HGDIOBJ);
            gdi::DeleteDC(mem);
            gdi::EndPaint(self.hwnd, &ps);
        }
    }

    fn show_menu(&self) {
        unsafe {
            let menu = wm::CreatePopupMenu();
            if menu.is_null() {
                return;
            }
            let add = |text: &str, id: usize, disabled: bool| {
                let w = platform::wide(text);
                let flags = wm::MF_STRING | if disabled { wm::MF_GRAYED } else { 0 };
                wm::AppendMenuW(menu, flags, id, w.as_ptr());
            };
            add("开始", MENU_START, self.running);
            add("停止", MENU_STOP, !self.running);
            wm::AppendMenuW(menu, wm::MF_SEPARATOR, 0, null());
            add("显示主窗口", MENU_SHOW_MAIN, false);
            add("隐藏桌面图标", MENU_HIDE, false);
            wm::AppendMenuW(menu, wm::MF_SEPARATOR, 0, null());
            add("退出", MENU_EXIT, false);

            let pt = platform::cursor_pos();
            wm::SetForegroundWindow(self.hwnd);
            let cmd = wm::TrackPopupMenu(
                menu,
                wm::TPM_RIGHTBUTTON | wm::TPM_RETURNCMD,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                null(),
            );
            wm::PostMessageW(self.hwnd, wm::WM_NULL, 0, 0);
            wm::DestroyMenu(menu);

            let msg = match cmd as usize {
                MENU_START | MENU_STOP => WM_WIDGET_TOGGLE,
                MENU_SHOW_MAIN => WM_WIDGET_SHOW_MAIN,
                MENU_HIDE => WM_WIDGET_HIDE,
                MENU_EXIT => WM_WIDGET_EXIT,
                _ => return,
            };
            wm::PostMessageW(self.main_hwnd, msg, 0, 0);
        }
    }

    fn handle_message(&mut self, msg: u32, wparam: WPARAM, _lparam: LPARAM) -> Option<LRESULT> {
        match msg {
            wm::WM_ERASEBKGND => Some(1),
            wm::WM_PAINT => {
                self.on_paint();
                Some(0)
            }
            wm::WM_MOUSEMOVE => {
                if !self.hover {
                    self.hover = true;
                    self.invalidate();
                }
                unsafe {
                    let mut tme = kb::TRACKMOUSEEVENT {
                        cbSize: size_of::<kb::TRACKMOUSEEVENT>() as u32,
                        dwFlags: kb::TME_LEAVE,
                        hwndTrack: self.hwnd,
                        dwHoverTime: 0,
                    };
                    kb::TrackMouseEvent(&mut tme);
                }

                if self.dragging && (wparam & MK_LBUTTON as usize) != 0 {
                    let mouse = platform::cursor_pos();
                    let target = POINT {
                        x: mouse.x - self.grab_dx,
                        y: mouse.y - self.grab_dy,
                    };
                    let rc = self.window_rect();
                    if !self.moved
                        && (target.x - rc.left).abs() + (target.y - rc.top).abs() > 2
                    {
                        self.moved = true;
                    }
                    if self.moved {
                        self.set_position(target.x, target.y);
                    }
                }
                None
            }
            ctl::WM_MOUSELEAVE => {
                // 拖拽时鼠标离开窗口也要继续跟手，不能清掉 dragging
                if self.hover {
                    self.hover = false;
                    self.invalidate();
                }
                None
            }
            wm::WM_LBUTTONDOWN => {
                self.dragging = true;
                self.moved = false;
                let pt = platform::cursor_pos();
                let rc = self.window_rect();
                self.grab_dx = pt.x - rc.left;
                self.grab_dy = pt.y - rc.top;
                unsafe {
                    kb::SetCapture(self.hwnd);
                }
                Some(0)
            }
            wm::WM_LBUTTONUP => {
                if self.dragging {
                    self.dragging = false;
                    unsafe {
                        kb::ReleaseCapture();
                    }
                    if self.moved {
                        self.ensure_on_screen();
                        unsafe {
                            wm::PostMessageW(self.main_hwnd, WM_WIDGET_MOVED, 0, 0);
                        }
                    } else {
                        unsafe {
                            wm::PostMessageW(self.main_hwnd, WM_WIDGET_TOGGLE, 0, 0);
                        }
                    }
                }
                Some(0)
            }
            wm::WM_RBUTTONUP => {
                self.show_menu();
                Some(0)
            }
            wm::WM_DESTROY => {
                if !self.tip.is_null() {
                    unsafe {
                        wm::DestroyWindow(self.tip);
                    }
                    self.tip = null_mut();
                }
                None
            }
            _ => None,
        }
    }
}

impl Drop for WidgetState {
    fn drop(&mut self) {
        unsafe {
            if !self.hbrush_bg.is_null() {
                gdi::DeleteObject(self.hbrush_bg as gdi::HGDIOBJ);
            }
        }
    }
}

fn widget_tooltip(running: bool) -> String {
    if running {
        "自动滚轮-Rust：运行中\n单击停止 · 右键更多".to_string()
    } else {
        "自动滚轮-Rust：已停止\n单击开始 · 右键更多".to_string()
    }
}

unsafe fn set_tooltip_text(st: &WidgetState, text: &str) {
    if st.tip.is_null() {
        return;
    }
    let mut ti: ctl::TTTOOLINFOW = std::mem::zeroed();
    ti.cbSize = size_of::<ctl::TTTOOLINFOW>() as u32;
    ti.uFlags = ctl::TTF_IDISHWND | ctl::TTF_SUBCLASS;
    ti.hwnd = st.hwnd;
    ti.uId = st.hwnd as usize;
    let w = platform::wide(text);
    ti.lpszText = w.as_ptr() as *mut u16;
    wm::SendMessageW(st.tip, ctl::TTM_UPDATETIPTEXTW, 0, &ti as *const _ as isize);
}

fn create_tooltip(st: &mut WidgetState) {
    unsafe {
        let cls = ctl::TOOLTIPS_CLASSW;
        let hwnd = wm::CreateWindowExW(
            wm::WS_EX_TOPMOST,
            cls,
            null(),
            wm::WS_POPUP | ctl::TTS_ALWAYSTIP | ctl::TTS_NOPREFIX,
            0,
            0,
            0,
            0,
            st.hwnd,
            null_mut(),
            st.hinstance,
            null(),
        );
        if hwnd.is_null() {
            return;
        }

        let mut ti: ctl::TTTOOLINFOW = std::mem::zeroed();
        ti.cbSize = size_of::<ctl::TTTOOLINFOW>() as u32;
        ti.uFlags = ctl::TTF_IDISHWND | ctl::TTF_SUBCLASS;
        ti.hwnd = st.hwnd;
        ti.uId = st.hwnd as usize;
        ti.hinst = st.hinstance;
        let w = platform::wide(&widget_tooltip(false));
        ti.lpszText = w.as_ptr() as *mut u16;
        wm::SendMessageW(hwnd, ctl::TTM_ADDTOOLW, 0, &ti as *const _ as isize);
        // ToolTip 默认值：InitialDelay = 350ms，ReshowDelay = 100ms
        wm::SendMessageW(hwnd, ctl::TTM_SETDELAYTIME, ctl::TTDT_INITIAL as usize, 350);
        wm::SendMessageW(hwnd, ctl::TTM_SETDELAYTIME, ctl::TTDT_RESHOW as usize, 100);
        st.tip = hwnd;
    }
}

fn state_ptr() -> *mut WidgetState {
    WIDGET_PTR.load(SeqCst)
}

/// 创建桌面悬浮图标窗口（尚不显示）。返回窗口句柄，失败返回空指针。
pub fn create(main_hwnd: HWND) -> HWND {
    let dpi = platform::system_dpi();
    let ratio = (dpi as f64 / 96.0).max(1.0);
    let size = (64.0 * ratio).round() as i32;
    let radius = (16.0 * ratio).round() as i32;
    let border = std::cmp::max(2, (2.0 * ratio).round() as i32);
    let margin = (24.0 * ratio).round() as i32;

    let hbrush_bg = unsafe { gdi::CreateSolidBrush(pal::colorref(pal::WIDGET_BG)) };

    let state = Box::new(WidgetState {
        hwnd: null_mut(),
        main_hwnd,
        hinstance: null_mut(),
        size,
        radius,
        border,
        margin,
        running: false,
        hover: false,
        dragging: false,
        moved: false,
        grab_dx: 0,
        grab_dy: 0,
        tip: null_mut(),
        hbrush_bg,
    });
    let state_ptr = Box::into_raw(state);

    unsafe {
        let hinst = GetModuleHandleW(null());
        (*state_ptr).hinstance = hinst;

        if !CLASS_REGISTERED.swap(true, SeqCst) {
            let cls = platform::wide("AutoScrollWidgetWnd");
            let wc = wm::WNDCLASSEXW {
                cbSize: size_of::<wm::WNDCLASSEXW>() as u32,
                style: wm::CS_HREDRAW | wm::CS_VREDRAW,
                lpfnWndProc: Some(widget_wndproc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinst,
                hIcon: null_mut(),
                hCursor: wm::LoadCursorW(null_mut(), wm::IDC_HAND),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: cls.as_ptr(),
                hIconSm: null_mut(),
            };
            wm::RegisterClassExW(&wc);
        }

        let cls = platform::wide("AutoScrollWidgetWnd");
        let hwnd = wm::CreateWindowExW(
            wm::WS_EX_TOOLWINDOW | wm::WS_EX_NOACTIVATE | wm::WS_EX_TOPMOST,
            cls.as_ptr(),
            null(),
            wm::WS_POPUP,
            0,
            0,
            size,
            size,
            null_mut(),
            null_mut(),
            hinst,
            state_ptr as *const _,
        );

        if hwnd.is_null() {
            drop(Box::from_raw(state_ptr));
            return null_mut();
        }

        WIDGET_PTR.store(state_ptr, SeqCst);
        (*state_ptr).hwnd = hwnd;
        (*state_ptr).update_region();
        create_tooltip(&mut *state_ptr);
        hwnd
    }
}

/// 销毁悬浮图标窗口并释放其状态（退出时调用）
pub fn destroy() {
    let ptr = state_ptr();
    if ptr.is_null() {
        return;
    }
    unsafe {
        let hwnd = (*ptr).hwnd;
        if !hwnd.is_null() && wm::IsWindow(hwnd) != 0 {
            wm::DestroyWindow(hwnd);
        }
    }
    // 正常情况下 WM_NCDESTROY 已把状态释放并清空 WIDGET_PTR；兜底清理
    let ptr = WIDGET_PTR.swap(null_mut(), SeqCst);
    if !ptr.is_null() {
        unsafe {
            drop(Box::from_raw(ptr));
        }
    }
}

pub fn set_running(running: bool) {
    let ptr = state_ptr();
    if ptr.is_null() {
        return;
    }
    unsafe {
        (*ptr).set_running(running);
    }
}

pub fn place_default() {
    let ptr = state_ptr();
    if ptr.is_null() {
        return;
    }
    unsafe {
        (*ptr).place_default();
    }
}

pub fn ensure_on_screen() {
    let ptr = state_ptr();
    if ptr.is_null() {
        return;
    }
    unsafe {
        (*ptr).ensure_on_screen();
    }
}

pub fn set_position(x: i32, y: i32) {
    let ptr = state_ptr();
    if ptr.is_null() {
        return;
    }
    unsafe {
        (*ptr).set_position(x, y);
    }
}

/// 当前窗口位置（GetWindowRect 的左上角，对应 C# 的 Left/Top）
pub fn location() -> (i32, i32) {
    let ptr = state_ptr();
    if ptr.is_null() {
        return (0, 0);
    }
    unsafe {
        let rc = (*ptr).window_rect();
        (rc.left, rc.top)
    }
}

pub fn show() {
    let ptr = state_ptr();
    if ptr.is_null() {
        return;
    }
    unsafe {
        wm::ShowWindow((*ptr).hwnd, wm::SW_SHOWNOACTIVATE);
    }
}

pub fn hide() {
    let ptr = state_ptr();
    if ptr.is_null() {
        return;
    }
    unsafe {
        wm::ShowWindow((*ptr).hwnd, wm::SW_HIDE);
    }
}

unsafe extern "system" fn widget_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == wm::WM_NCCREATE {
        let cs = &*(lparam as *const wm::CREATESTRUCTW);
        let st = cs.lpCreateParams as *mut WidgetState;
        wm::SetWindowLongPtrW(hwnd, wm::GWLP_USERDATA, st as isize);
        if !st.is_null() {
            (*st).hwnd = hwnd;
        }
        return wm::DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    if msg == wm::WM_NCDESTROY {
        let p = wm::GetWindowLongPtrW(hwnd, wm::GWLP_USERDATA) as *mut WidgetState;
        wm::SetWindowLongPtrW(hwnd, wm::GWLP_USERDATA, 0);
        let _ = WIDGET_PTR.compare_exchange(p, null_mut(), SeqCst, SeqCst);
        let r = wm::DefWindowProcW(hwnd, msg, wparam, lparam);
        if !p.is_null() {
            drop(Box::from_raw(p));
        }
        return r;
    }

    let ptr = wm::GetWindowLongPtrW(hwnd, wm::GWLP_USERDATA) as *mut WidgetState;
    if ptr.is_null() {
        return wm::DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        st.handle_message(msg, wparam, lparam)
    }));
    match result {
        Ok(Some(v)) => v,
        _ => wm::DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
