//! 热键的展示文案（与原 C# 版 HotkeyText 一致）。

use crate::config::{MOD_ALT, MOD_CONTROL, MOD_SHIFT};

pub fn name_only(vk: u32) -> String {
    if (0x70..=0x87).contains(&vk) {
        return format!("F{}", vk - 0x70 + 1);
    }
    if (0x41..=0x5A).contains(&vk) {
        return ((vk as u8) as char).to_string();
    }
    if (0x30..=0x39).contains(&vk) {
        return ((vk as u8) as char).to_string();
    }
    if (0x60..=0x69).contains(&vk) {
        return format!("小键盘{}", vk - 0x60);
    }
    format!("0x{:02X}", vk)
}

pub fn text(modules: u32, vk: u32) -> String {
    if vk == 0 {
        return "未设置".to_string();
    }

    let mut s = String::new();
    if modules & MOD_CONTROL != 0 {
        s.push_str("Ctrl+");
    }
    if modules & MOD_ALT != 0 {
        s.push_str("Alt+");
    }
    if modules & MOD_SHIFT != 0 {
        s.push_str("Shift+");
    }
    s.push_str(&name_only(vk));
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_keys() {
        assert_eq!(name_only(0x77), "F8");
        assert_eq!(name_only(0x87), "F24");
        assert_eq!(name_only(0x41), "A");
        assert_eq!(name_only(0x39), "9");
        assert_eq!(name_only(0x60), "小键盘0");
        assert_eq!(name_only(0x69), "小键盘9");
        assert_eq!(name_only(0x25), "0x25");
        assert_eq!(text(0, 0), "未设置");
        assert_eq!(text(0, 0x77), "F8");
        assert_eq!(text(MOD_CONTROL | MOD_ALT | MOD_SHIFT, 0x41), "Ctrl+Alt+Shift+A");
        assert_eq!(text(MOD_ALT | MOD_CONTROL, 0x31), "Ctrl+Alt+1");
    }
}
