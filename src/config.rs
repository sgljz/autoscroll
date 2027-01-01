//! 配置持久化：与 exe 同目录的 AutoScroll.ini（删掉本文件即可恢复默认）。
//!
//! 键名、取值、解析规则、原子写入方式与原 C# 版 AppConfig 逐项一致，可直接复用已有配置文件。

use std::fs;
use std::path::{Path, PathBuf};

/// 触发内容（枚举值与 C# 版 TriggerAction / 界面下拉框索引一致）
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TriggerAction {
    WheelUp = 0,
    WheelDown = 1,
    MiddleClick = 2,
}

impl TriggerAction {
    pub fn from_index(idx: i32) -> TriggerAction {
        match idx {
            0 => TriggerAction::WheelUp,
            2 => TriggerAction::MiddleClick,
            _ => TriggerAction::WheelDown,
        }
    }

    pub fn as_index(self) -> i32 {
        self as i32
    }
}

pub const MOD_ALT: u32 = 0x0001;
pub const MOD_CONTROL: u32 = 0x0002;
pub const MOD_SHIFT: u32 = 0x0004;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppConfig {
    pub start_mod: u32,
    pub start_vk: u32,
    pub stop_mod: u32,
    pub stop_vk: u32,
    pub interval: i32,
    pub action: TriggerAction,
    pub sound: bool,
    /// 桌面悬浮图标是否显示
    pub widget_show: bool,
    /// 悬浮图标位置；i32::MIN 表示尚未记录（对应 C# 的 int.MinValue）
    pub widget_x: i32,
    pub widget_y: i32,
}

impl AppConfig {
    pub const DEFAULT_START_VK: u32 = 0x77; // F8
    pub const DEFAULT_STOP_VK: u32 = 0x79; // F10
    pub const DEFAULT_INTERVAL: i32 = 50;

    pub const MIN_INTERVAL: i32 = 10;
    pub const MAX_INTERVAL: i32 = 10000;

    pub const NO_POS: i32 = i32::MIN;

    pub fn default_config() -> Self {
        AppConfig {
            start_mod: 0,
            start_vk: Self::DEFAULT_START_VK,
            stop_mod: 0,
            stop_vk: Self::DEFAULT_STOP_VK,
            interval: Self::DEFAULT_INTERVAL,
            action: TriggerAction::WheelDown,
            sound: true,
            widget_show: true,
            widget_x: Self::NO_POS,
            widget_y: Self::NO_POS,
        }
    }

    /// 程序所在目录（exe 同目录）
    pub fn exe_dir() -> PathBuf {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."))
    }

    pub fn file_path() -> PathBuf {
        Self::exe_dir().join("AutoScroll.ini")
    }

    pub fn load() -> Self {
        Self::load_from(&Self::file_path())
    }

    pub fn load_from(path: &Path) -> Self {
        match fs::read(path) {
            Ok(bytes) => {
                let text = String::from_utf8_lossy(&bytes);
                let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
                Self::parse(text)
            }
            // 读不出来就用默认值，不打断启动
            Err(_) => Self::default_config(),
        }
    }

    pub fn parse(text: &str) -> Self {
        let mut c = Self::default_config();

        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }

            let Some(eq) = line.find('=') else { continue };
            if eq == 0 {
                continue;
            }

            let key = line[..eq].trim().to_ascii_lowercase();
            let val = line[eq + 1..].trim();

            match key.as_str() {
                "startmod" => {
                    if let Ok(v) = val.parse::<u32>() {
                        c.start_mod = v & 0x7;
                    }
                }
                "startvk" => {
                    if let Ok(v) = val.parse::<u32>() {
                        if v > 0 && v <= 0xFF {
                            c.start_vk = v;
                        }
                    }
                }
                "stopmod" => {
                    if let Ok(v) = val.parse::<u32>() {
                        c.stop_mod = v & 0x7;
                    }
                }
                "stopvk" => {
                    if let Ok(v) = val.parse::<u32>() {
                        if v > 0 && v <= 0xFF {
                            c.stop_vk = v;
                        }
                    }
                }
                "interval" => {
                    if let Ok(v) = val.parse::<i32>() {
                        if (Self::MIN_INTERVAL..=Self::MAX_INTERVAL).contains(&v) {
                            c.interval = v;
                        }
                    }
                }
                "action" => match val.to_ascii_lowercase().as_str() {
                    "up" => c.action = TriggerAction::WheelUp,
                    "down" => c.action = TriggerAction::WheelDown,
                    "middle" => c.action = TriggerAction::MiddleClick,
                    _ => {}
                },
                // 与 C# 版一致：只认 1/true/on/yes，其余一律视为关闭
                "sound" => c.sound = parse_yes(val),
                "widgetshow" => c.widget_show = parse_yes(val),
                "widgetx" => {
                    if let Ok(v) = val.parse::<i32>() {
                        c.widget_x = v;
                    }
                }
                "widgety" => {
                    if let Ok(v) = val.parse::<i32>() {
                        c.widget_y = v;
                    }
                }
                _ => {}
            }
        }

        if c.start_vk == c.stop_vk && c.start_mod == c.stop_mod {
            c.stop_mod = 0;
            c.stop_vk = Self::DEFAULT_STOP_VK;
            if c.start_vk == c.stop_vk && c.start_mod == c.stop_mod {
                c.start_mod = 0;
                c.start_vk = Self::DEFAULT_START_VK;
            }
        }

        c
    }

    pub fn to_ini_string(&self) -> String {
        let action = match self.action {
            TriggerAction::WheelUp => "up",
            TriggerAction::WheelDown => "down",
            TriggerAction::MiddleClick => "middle",
        };

        let mut lines = vec![
            "# AutoScroll 配置（删掉本文件即可恢复默认）".to_string(),
            format!("startMod={}", self.start_mod),
            format!("startVk={}", self.start_vk),
            format!("stopMod={}", self.stop_mod),
            format!("stopVk={}", self.stop_vk),
            format!("interval={}", self.interval),
            format!("action={}", action),
            format!("sound={}", if self.sound { "1" } else { "0" }),
            format!("widgetShow={}", if self.widget_show { "1" } else { "0" }),
        ];

        if self.widget_x != Self::NO_POS && self.widget_y != Self::NO_POS {
            lines.push(format!("widgetX={}", self.widget_x));
            lines.push(format!("widgetY={}", self.widget_y));
        }

        let mut s = lines.join("\r\n");
        s.push_str("\r\n");
        s
    }

    pub fn save(&self) {
        let path = Self::file_path();
        let tmp = path.with_extension("ini.tmp");

        // 只读目录等情况下静默失败，功能不受影响
        let _ = (|| -> std::io::Result<()> {
            fs::write(&tmp, self.to_ini_string().as_bytes())?;
            if path.exists() {
                if fs::rename(&tmp, &path).is_err() {
                    let _ = fs::remove_file(&path);
                    fs::rename(&tmp, &path)?;
                }
            } else {
                fs::rename(&tmp, &path)?;
            }
            Ok(())
        })();
    }
}

fn parse_yes(s: &str) -> bool {
    matches!(
        s.to_ascii_lowercase().as_str(),
        "1" | "true" | "on" | "yes"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_existing_csharp_ini() {
        let text = "# AutoScroll 配置（删掉本文件即可恢复默认）\r\n\
                    startMod=0\r\nstartVk=119\r\nstopMod=0\r\nstopVk=121\r\n\
                    interval=50\r\naction=down\r\nsound=1\r\nwidgetShow=1\r\n\
                    widgetX=3226\r\nwidgetY=505\r\n";
        let c = AppConfig::parse(text);
        assert_eq!(c.start_mod, 0);
        assert_eq!(c.start_vk, 0x77);
        assert_eq!(c.stop_mod, 0);
        assert_eq!(c.stop_vk, 0x79);
        assert_eq!(c.interval, 50);
        assert_eq!(c.action, TriggerAction::WheelDown);
        assert!(c.sound);
        assert!(c.widget_show);
        assert_eq!(c.widget_x, 3226);
        assert_eq!(c.widget_y, 505);
    }

    #[test]
    fn defaults_and_round_trip() {
        let c = AppConfig::default_config();
        assert_eq!(c.interval, 50);
        assert_eq!(c.action, TriggerAction::WheelDown);
        assert_eq!(c.widget_x, AppConfig::NO_POS);
        assert_eq!(AppConfig::parse(&c.to_ini_string()), c);

        // 有悬浮图标坐标时保留坐标行；没有时不写坐标行
        let mut c2 = c.clone();
        assert!(!c2.to_ini_string().contains("widgetX"));
        c2.widget_x = 100;
        c2.widget_y = 200;
        c2.action = TriggerAction::WheelUp;
        let s = c2.to_ini_string();
        assert!(s.contains("action=up"));
        assert!(s.contains("widgetX=100"));
        assert!(s.contains("widgetY=200"));
        assert_eq!(AppConfig::parse(&s), c2);
    }

    #[test]
    fn parses_all_action_values() {
        assert_eq!(AppConfig::parse("action=up\n").action, TriggerAction::WheelUp);
        assert_eq!(AppConfig::parse("action=DOWN\n").action, TriggerAction::WheelDown);
        assert_eq!(AppConfig::parse("action=middle\n").action, TriggerAction::MiddleClick);
        // 非法值保持默认（向下滚）
        assert_eq!(AppConfig::parse("action=sideways\n").action, TriggerAction::WheelDown);
    }

    #[test]
    fn duplicate_hotkeys_fall_back() {
        let c = AppConfig::parse("startMod=2\nstartVk=65\nstopMod=2\nstopVk=65\n");
        assert_eq!((c.stop_mod, c.stop_vk), (0, AppConfig::DEFAULT_STOP_VK));
        assert_eq!((c.start_mod, c.start_vk), (2, 65));

        let c = AppConfig::parse("startMod=0\nstartVk=121\nstopMod=0\nstopVk=121\n");
        assert_eq!((c.stop_mod, c.stop_vk), (0, AppConfig::DEFAULT_STOP_VK));
        assert_eq!((c.start_mod, c.start_vk), (0, AppConfig::DEFAULT_START_VK));
    }

    #[test]
    fn rejects_out_of_range_values() {
        let c = AppConfig::parse("interval=5\nstartVk=300\nstopVk=0\nsound=maybe\nwidgetshow=off\n");
        assert_eq!(c.interval, 50);
        assert_eq!(c.start_vk, 0x77);
        assert_eq!(c.stop_vk, 0x79);
        assert!(!c.sound);
        assert!(!c.widget_show);
    }
}
