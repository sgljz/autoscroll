//! 触发器（高精度注入线程）—— 核心模块。
//!
//! 对应原 C# 版 Injector：
//!   - 独立线程，启动后立刻触发第一次，随后按间隔周期触发
//!   - QueryPerformanceCounter 误差补偿；落后超过一整个周期时重新对齐、不补发
//!   - 运行期间 timeBeginPeriod(1)，短间隔（<= 50ms）在周期末尾自旋 1.5ms 保精度
//!   - 间隔 / 动作用原子量存储，运行中修改下一拍立即生效
//!   - DryRun：自检模式，不注入真实输入，只计数与计时
//!   - Fired 回调：给自检记录每次触发的实际时刻
//!   - 停止：置位停止事件并等待线程退出（最多 2 秒），超时写崩溃日志并返回 false

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows_sys::Win32::System::Performance::{
    QueryPerformanceCounter, QueryPerformanceFrequency,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, GetCurrentThread, ResetEvent, SetEvent, SetThreadPriority, WaitForSingleObject,
    THREAD_PRIORITY_ABOVE_NORMAL,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP,
    MOUSEEVENTF_WHEEL, MOUSEINPUT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::WHEEL_DELTA;

use crate::config::{AppConfig, TriggerAction};
use crate::crashlog;

type FiredCallback = Arc<dyn Fn() + Send + Sync>;

struct InjectorInner {
    running: AtomicBool,
    interval_ms: AtomicI32,
    action: AtomicI32,
    count: AtomicI64,
    failed: AtomicI32,
    dry_run: AtomicBool,
    last_error: Mutex<Option<String>>,
    on_fired: Mutex<Option<FiredCallback>>,
}

pub struct Injector {
    inner: Arc<InjectorInner>,
    thread: Mutex<Option<JoinHandle<()>>>,
    stop_event: isize,
    period_active: AtomicBool,
}

// 停止事件句柄只在持有 Injector 的线程里使用；句柄值本身可安全跨线程传递。
unsafe impl Send for Injector {}

impl Injector {
    pub fn new() -> Self {
        let stop_event = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
        Injector {
            inner: Arc::new(InjectorInner {
                running: AtomicBool::new(false),
                interval_ms: AtomicI32::new(AppConfig::DEFAULT_INTERVAL),
                action: AtomicI32::new(TriggerAction::WheelDown.as_index()),
                count: AtomicI64::new(0),
                failed: AtomicI32::new(0),
                dry_run: AtomicBool::new(false),
                last_error: Mutex::new(None),
                on_fired: Mutex::new(None),
            }),
            thread: Mutex::new(None),
            stop_event: stop_event as isize,
            period_active: AtomicBool::new(false),
        }
    }

    pub fn running(&self) -> bool {
        self.inner.running.load(SeqCst)
    }

    pub fn count(&self) -> i64 {
        self.inner.count.load(SeqCst)
    }

    pub fn failed(&self) -> i32 {
        self.inner.failed.load(SeqCst)
    }

    /// 注入线程异常退出时留下原因，供界面提示
    pub fn last_error(&self) -> Option<String> {
        self.inner.last_error.lock().unwrap().clone()
    }

    pub fn interval_ms(&self) -> i32 {
        self.inner.interval_ms.load(SeqCst)
    }

    pub fn set_dry_run(&self, v: bool) {
        self.inner.dry_run.store(v, SeqCst);
    }

    /// 设置每次触发后的回调（自检用）
    pub fn set_on_fired(&self, cb: impl Fn() + Send + Sync + 'static) {
        *self.inner.on_fired.lock().unwrap() = Some(Arc::new(cb));
    }

    pub fn set_interval(&self, mut ms: i32) {
        if ms < AppConfig::MIN_INTERVAL {
            ms = AppConfig::MIN_INTERVAL;
        }
        if ms > AppConfig::MAX_INTERVAL {
            ms = AppConfig::MAX_INTERVAL;
        }
        self.inner.interval_ms.store(ms, SeqCst);
    }

    pub fn set_action(&self, action: TriggerAction) {
        self.inner.action.store(action.as_index(), SeqCst);
    }

    pub fn start(&self) -> bool {
        let mut guard = self.thread.lock().unwrap();
        if self.inner.running.load(SeqCst) {
            return true;
        }

        // 防御：上一轮线程若因异常没退干净，绝不并发两条注入线程
        if let Some(h) = guard.as_ref() {
            if !h.is_finished() {
                *self.inner.last_error.lock().unwrap() =
                    Some("上一次的注入线程还没有退出，请稍后再试。".to_string());
                return false;
            }
        }
        *guard = None;

        self.inner.count.store(0, SeqCst);
        self.inner.failed.store(0, SeqCst);
        *self.inner.last_error.lock().unwrap() = None;

        let ev = self.stop_event as HANDLE;
        if !ev.is_null() {
            unsafe {
                ResetEvent(ev);
            }
        }

        if !self.period_active.swap(true, SeqCst) {
            unsafe {
                timeBeginPeriod(1);
            }
        }
        self.inner.running.store(true, SeqCst);

        let inner = self.inner.clone();
        let stop_event = self.stop_event;
        let handle = thread::Builder::new()
            .name("AutoScroll.Loop".to_string())
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    loop_core(&inner, stop_event);
                }));

                if let Err(payload) = result {
                    let msg = panic_message(&payload);
                    inner.running.store(false, SeqCst);
                    *inner.last_error.lock().unwrap() = Some(msg.clone());
                    crashlog::write(&format!("注入线程异常：{msg}"));
                }
            })
            .expect("无法创建注入线程");

        *guard = Some(handle);
        drop(guard);
        true
    }

    pub fn stop(&self) -> bool {
        self.inner.running.store(false, SeqCst);
        let ev = self.stop_event as HANDLE;
        if !ev.is_null() {
            unsafe {
                SetEvent(ev);
            }
        }

        let handle = self.thread.lock().unwrap().take();
        let had_period = self.period_active.swap(false, SeqCst);

        let mut stopped = true;
        if let Some(h) = handle {
            // 最多等 2 秒（对应 C# 的 Thread.Join(2000)）
            let begin = Instant::now();
            while !h.is_finished() {
                if begin.elapsed() >= Duration::from_millis(2000) {
                    break;
                }
                thread::sleep(Duration::from_millis(1));
            }
            if h.is_finished() {
                stopped = h.join().is_ok();
            } else {
                stopped = false;
            }
        }

        if had_period {
            unsafe {
                timeEndPeriod(1);
            }
        }

        if !stopped {
            crashlog::write("注入线程在 2 秒内没有退出。");
        }
        stopped
    }
}

impl Default for Injector {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Injector {
    fn drop(&mut self) {
        let _ = self.stop();
        let ev = self.stop_event as HANDLE;
        if !ev.is_null() {
            unsafe {
                CloseHandle(ev);
            }
            self.stop_event = 0;
        }
    }
}

fn panic_message(payload: &Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "未知异常".to_string()
    }
}

fn loop_core(inner: &InjectorInner, stop_event: isize) {
    let mut freq: i64 = 0;
    let mut t0: i64 = 0;
    unsafe {
        QueryPerformanceFrequency(&mut freq);
        QueryPerformanceCounter(&mut t0);
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
    }
    if freq <= 0 {
        freq = 1;
    }

    let ticks = || -> i64 {
        let mut t: i64 = 0;
        unsafe {
            QueryPerformanceCounter(&mut t);
        }
        t - t0
    };

    let stop_event = stop_event as HANDLE;
    let mut next: i64 = 0; // 0 => 立刻触发第一次

    while inner.running.load(SeqCst) {
        let now = ticks();

        if now >= next {
            if !inner.running.load(SeqCst) {
                break;
            }

            if !inner.dry_run.load(SeqCst) {
                fire(inner, inner.action.load(SeqCst));
            }
            inner.count.fetch_add(1, SeqCst);

            let cb = inner.on_fired.lock().unwrap().clone();
            if let Some(cb) = cb {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| cb()));
            }

            let mut span = inner.interval_ms.load(SeqCst) as i64 * freq / 1000;
            if span < 1 {
                span = 1;
            }
            next += span;

            // 落后超过一整个周期（例如系统卡顿或间隔刚被调小）时重新对齐，不补发
            if next <= now {
                next = now + span;
            }
            continue;
        }

        let remain_ms = (next - now) as f64 * 1000.0 / freq as f64;
        let interval = inner.interval_ms.load(SeqCst);

        // 短间隔才在最后 1.5ms 自旋；长间隔直接等待，避免长时间占用 CPU
        let spin_ms = if interval <= 50 { 1.5 } else { 0.0 };

        if remain_ms > spin_ms {
            let mut wait = (remain_ms - spin_ms) as i32;
            if wait < 1 {
                wait = 1;
            }
            if !stop_event.is_null() {
                if unsafe { WaitForSingleObject(stop_event, wait as u32) } == WAIT_OBJECT_0 {
                    break;
                }
            } else {
                thread::sleep(Duration::from_millis(wait as u64));
            }
        } else {
            for _ in 0..120 {
                std::hint::spin_loop();
            }
        }
    }
}

/// 构造一次触发对应的 SendInput 输入序列。
/// 0 = 向上滚（+120）、2 = 中键单击（按下+抬起）、其余 = 向下滚（-120）。
fn build_inputs(action: i32) -> Vec<INPUT> {
    match action {
        0 => vec![mouse_input(MOUSEEVENTF_WHEEL, WHEEL_DELTA as i32)],
        2 => vec![
            mouse_input(MOUSEEVENTF_MIDDLEDOWN, 0),
            mouse_input(MOUSEEVENTF_MIDDLEUP, 0),
        ],
        _ => vec![mouse_input(MOUSEEVENTF_WHEEL, -(WHEEL_DELTA as i32))],
    }
}

/// 执行一次触发；SendInput 发送条数不足时记失败。
fn fire(inner: &InjectorInner, action: i32) {
    let inputs = build_inputs(action);

    let sent = unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        )
    };
    if sent as usize != inputs.len() {
        inner.failed.fetch_add(1, SeqCst);
    }
}

fn mouse_input(flag: u32, data: i32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: data as u32,
                dwFlags: flag,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe fn unpack(input: &INPUT) -> (u32, i32, u32) {
        let mi = input.Anonymous.mi;
        (input.r#type, mi.mouseData as i32, mi.dwFlags)
    }

    #[test]
    fn input_size_matches_win32() {
        let expect = if usize::BITS == 64 { 40 } else { 28 };
        assert_eq!(std::mem::size_of::<INPUT>(), expect);
    }

    #[test]
    fn action_maps_to_expected_inputs() {
        unsafe {
            let up = build_inputs(0);
            assert_eq!(up.len(), 1);
            assert_eq!(unpack(&up[0]), (INPUT_MOUSE, 120, MOUSEEVENTF_WHEEL));

            let down = build_inputs(1);
            assert_eq!(down.len(), 1);
            assert_eq!(unpack(&down[0]), (INPUT_MOUSE, -120, MOUSEEVENTF_WHEEL));

            let mid = build_inputs(2);
            assert_eq!(mid.len(), 2);
            assert_eq!(unpack(&mid[0]), (INPUT_MOUSE, 0, MOUSEEVENTF_MIDDLEDOWN));
            assert_eq!(unpack(&mid[1]), (INPUT_MOUSE, 0, MOUSEEVENTF_MIDDLEUP));

            // 非法动作值回退为向下滚（与 C# Fire 的默认分支一致）
            let fallback = build_inputs(99);
            assert_eq!(unpack(&fallback[0]), (INPUT_MOUSE, -120, MOUSEEVENTF_WHEEL));
        }
    }

    #[test]
    fn interval_is_clamped() {
        let inj = Injector::new();
        inj.set_interval(5);
        assert_eq!(inj.interval_ms(), AppConfig::MIN_INTERVAL);
        inj.set_interval(99_999);
        assert_eq!(inj.interval_ms(), AppConfig::MAX_INTERVAL);
        inj.set_interval(50);
        assert_eq!(inj.interval_ms(), 50);
    }
}
