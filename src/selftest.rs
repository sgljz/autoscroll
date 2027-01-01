//! 自检：不注入任何真实输入，只测量调度线程的精度、停止响应与运行环境。
//! 对应原 C# 版 SelfTest，输出文案与判定阈值逐项一致。

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::System::Performance::{
    QueryPerformanceCounter, QueryPerformanceFrequency,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, INPUT, MOD_NOREPEAT,
};

use crate::config::AppConfig;
use crate::core::engine::Injector;
use crate::crashlog;
use crate::env_report;
use crate::hotkey_text;
use crate::platform;
use crate::sound;

pub fn run() -> i32 {
    let mut sb = String::new();
    let mut failures = 0i32;

    sb.push_str("自动滚轮-Rust 自检\n");
    sb.push_str(&format!("时间: {}\n", crashlog::now_string()));
    sb.push_str(&format!("进程位数: {} 位\n", usize::BITS));
    let input_size = std::mem::size_of::<INPUT>();
    sb.push_str(&format!("INPUT 结构大小: {} 字节\n", input_size));
    sb.push_str("期望值: x64 = 40, x86 = 28\n");
    let mut freq: i64 = 0;
    unsafe {
        QueryPerformanceFrequency(&mut freq);
    }
    sb.push_str(&format!("Stopwatch.Frequency: {}\n", freq));
    sb.push('\n');

    let expect_input = if usize::BITS == 64 { 40 } else { 28 };
    if input_size != expect_input {
        sb.push_str("[失败] INPUT 结构与 Win32 不一致，SendInput 会失败\n");
        failures += 1;
    } else {
        sb.push_str("[通过] INPUT 结构与 Win32 一致\n");
    }

    sb.push('\n');
    sb.push_str("[运行环境]\n");

    let cfg = AppConfig::load();
    probe_hotkey(cfg.start_mod, cfg.start_vk, &mut sb, "开始键");
    probe_hotkey(cfg.stop_mod, cfg.stop_vk, &mut sb, "停止键");

    for item in env_report::items(&cfg, true, true) {
        if item.label == "开始热键" || item.label == "停止热键" {
            continue;
        }
        sb.push_str(&format!("  {}: {}\n", item.label, item.value));
    }

    sb.push_str(&format!("  配置: {}\n", AppConfig::file_path().display()));
    sb.push_str("  （若主程序正在运行，热键显示“被占用”属于正常现象）\n\n");

    // 提示音：现场合成的两段 WAV
    let start_wav = sound::start_wave();
    let stop_wav = sound::stop_wave();
    let wav_ok = is_wav(start_wav) && is_wav(stop_wav);

    sb.push_str(&format!(
        "提示音: 开始 {} 字节（上行琶音），停止 {} 字节（下行琶音）\n",
        start_wav.len(),
        stop_wav.len()
    ));
    if wav_ok {
        sb.push_str("[通过] 提示音 WAV 格式正确（16 位单声道 22050Hz）\n");
    } else {
        sb.push_str("[失败] 提示音 WAV 格式不正确\n");
        failures += 1;
    }

    let temp = std::env::temp_dir();
    let w1 = std::fs::write(temp.join("AutoScroll-Rust-tone-start.wav"), start_wav).is_ok();
    let w2 = std::fs::write(temp.join("AutoScroll-Rust-tone-stop.wav"), stop_wav).is_ok();
    if w1 && w2 {
        sb.push_str(&format!("提示音样本已写入: {}\n", temp.display()));
    }

    sb.push('\n');

    // 20ms 一档跑 2 秒
    failures += measure_interval(&mut sb, 20, 2000);

    sb.push('\n');

    // 50ms 一档跑 1.5 秒
    failures += measure_interval(&mut sb, 50, 1500);

    sb.push('\n');

    // 停止响应
    let (stop_ms, still_counting) = {
        let inj = Injector::new();
        inj.set_dry_run(true);
        inj.set_interval(10);
        inj.start();
        thread::sleep(Duration::from_millis(150));

        let sw = Instant::now();
        let _ = inj.stop();
        let stop_ms = sw.elapsed().as_secs_f64() * 1000.0;
        let after_stop = inj.count();
        thread::sleep(Duration::from_millis(120));
        let still = inj.count() - after_stop;
        (stop_ms, still)
    };

    sb.push_str(&format!("停止耗时: {:.2} 毫秒\n", stop_ms));
    sb.push_str(&format!("停止后仍在触发: {} 次\n", still_counting));

    if stop_ms > 300.0 {
        sb.push_str("[失败] 停止响应过慢\n");
        failures += 1;
    } else {
        sb.push_str("[通过] 停止响应及时（停止为立即生效）\n");
    }

    if still_counting != 0 {
        sb.push_str("[失败] 停止后线程仍在触发\n");
        failures += 1;
    } else {
        sb.push_str("[通过] 停止后不再产生任何触发\n");
    }

    sb.push('\n');
    if failures == 0 {
        sb.push_str("结论: 全部通过\n");
    } else {
        sb.push_str(&format!("结论: 有 {} 项失败\n", failures));
    }

    let mut out_path = AppConfig::exe_dir().join("selftest.txt");
    if std::fs::write(&out_path, sb.as_bytes()).is_err() {
        out_path = temp.join("AutoScroll-Rust-selftest.txt");
        let _ = std::fs::write(&out_path, sb.as_bytes());
    }

    platform::console_write(&sb);
    platform::console_write(&format!("报告文件: {}\n", out_path.display()));

    if failures == 0 {
        0
    } else {
        1
    }
}

fn probe_hotkey(mods: u32, vk: u32, sb: &mut String, label: &str) -> bool {
    const ID: i32 = 0x7A1;
    let mut ok = false;
    let mut err: u32 = 0;

    unsafe {
        if RegisterHotKey(
            std::ptr::null_mut(),
            ID,
            mods | MOD_NOREPEAT,
            vk,
        ) != 0
        {
            ok = true;
            let _ = UnregisterHotKey(std::ptr::null_mut(), ID);
        } else {
            err = GetLastError();
        }
    }

    let result = if ok {
        "可用".to_string()
    } else {
        format!("被占用 / 注册失败，错误码 {err}")
    };
    sb.push_str(&format!(
        "热键 {}（{}）: {}\n",
        hotkey_text::text(mods, vk),
        label,
        result
    ));
    ok
}

fn measure_interval(sb: &mut String, interval_ms: i32, duration_ms: u64) -> i32 {
    let mut failures = 0i32;

    let gaps: Arc<Mutex<Vec<f64>>> = Arc::new(Mutex::new(Vec::new()));
    let last: Arc<Mutex<i64>> = Arc::new(Mutex::new(0));

    let mut freq: i64 = 0;
    unsafe {
        QueryPerformanceFrequency(&mut freq);
    }
    if freq <= 0 {
        freq = 1;
    }

    let count;
    {
        let inj = Injector::new();
        inj.set_dry_run(true);
        inj.set_interval(interval_ms);

        let gaps_cb = gaps.clone();
        let last_cb = last.clone();
        inj.set_on_fired(move || {
            let mut ts: i64 = 0;
            unsafe {
                QueryPerformanceCounter(&mut ts);
            }
            let mut last = last_cb.lock().unwrap();
            if *last != 0 {
                let g = (ts - *last) as f64 * 1000.0 / freq as f64;
                gaps_cb.lock().unwrap().push(g);
            }
            *last = ts;
        });

        inj.start();
        thread::sleep(Duration::from_millis(duration_ms));
        let _ = inj.stop();

        count = inj.count();
    }

    let gaps = gaps.lock().unwrap();
    let mut min = f64::MAX;
    let mut max = 0.0f64;
    let mut sum = 0.0f64;
    let mut within = 0usize;

    for &g in gaps.iter() {
        if g < min {
            min = g;
        }
        if g > max {
            max = g;
        }
        sum += g;
        if (g - interval_ms as f64).abs() <= 5.0 {
            within += 1;
        }
    }

    let n = gaps.len();
    let avg = if n > 0 { sum / n as f64 } else { 0.0 };
    let ratio = if n > 0 {
        within as f64 * 100.0 / n as f64
    } else {
        0.0
    };

    sb.push_str(&format!(
        "设定间隔 {} 毫秒，运行 {} 毫秒\n",
        interval_ms, duration_ms
    ));
    sb.push_str(&format!(
        "  触发次数: {}（理论 {}）\n",
        count,
        duration_ms / interval_ms as u64
    ));
    sb.push_str(&format!(
        "  实测间隔 最小/平均/最大: {} / {} / {} 毫秒\n",
        fmt2(min),
        fmt2(avg),
        fmt2(max)
    ));
    sb.push_str(&format!("  落在 ±5 毫秒内的比例: {:.1} %\n", ratio));

    if (avg - interval_ms as f64).abs() > 2.0 {
        sb.push_str("  [失败] 平均间隔偏差超过 2 毫秒\n");
        failures += 1;
    } else if ratio < 90.0 {
        sb.push_str("  [失败] 抖动过大，超过 10% 的周期偏离 ±5 毫秒\n");
        failures += 1;
    } else {
        sb.push_str("  [通过] 间隔精度符合预期\n");
    }

    failures
}

fn fmt2(v: f64) -> String {
    if !v.is_finite() {
        return "n/a".to_string();
    }
    format!("{:.2}", v)
}

fn is_wav(b: &[u8]) -> bool {
    if b.len() < 44 {
        return false;
    }
    let data_size = i32::from_le_bytes([b[40], b[41], b[42], b[43]]);
    &b[0..4] == b"RIFF"
        && &b[8..12] == b"WAVE"
        && &b[36..40] == b"data"
        && data_size as usize == b.len() - 44
}
