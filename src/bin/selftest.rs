//! 控制台自检版（不带管理员清单，不弹 UAC）。
//! 用法：AutoScrollSelftest.exe（或主程序 AutoScroll.exe --selftest）

use autoscroll::{platform, selftest};

fn main() {
    platform::set_utf8_console_output();
    let code = selftest::run();
    std::process::exit(code);
}
