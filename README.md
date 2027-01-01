# 自动滚轮-Rust

![Rust](https://img.shields.io/badge/Rust-2021-orange?logo=rust)
![Windows](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D6?logo=windows)
![Release](https://img.shields.io/badge/release-v2.2.0-blue)
![License](https://img.shields.io/badge/license-MIT-green)

全局热键驱动的鼠标自动滚轮 / 中键触发工具：先按下开始热键，程序按设定间隔连续执行滚轮动作（向上滚 / 向下滚 / 滚轮按下即中键单击），按下停止热键立即停止。本项目是 C# 版（`自动滚轮-C#`）的完整 Rust 重写，单文件 exe、免安装。

> ⚠️ **风险提示**：模拟键鼠输入可能违反部分软件 / 游戏用户协议，存在被判定为第三方辅助的风险；请自行判断使用场景。程序需要管理员权限，才能对以管理员权限运行的前台窗口生效。

## 功能特性

- **全局热键启停**：默认 `F8` 开始、`F10` 停止，支持在界面直接按键录制改绑（F1–F24 / 字母 / 数字 / 小键盘，可加 Ctrl / Alt / Shift）
- **三种触发动作**：向上滚、向下滚、滚轮按下（中键单击），运行中切换下一拍即生效
- **高精度调度的连发引擎**：默认 50ms 一拍（范围 10–10000ms），首拍立即触发，QPC 误差补偿，落后一周期重对齐不补发，`timeBeginPeriod(1)` + 短间隔末尾自旋
- **桌面悬浮图标**：置顶、不抢焦点、可拖动并记忆位置，单击切换开始 / 停止，右键菜单（开始 / 停止 / 显示主窗口 / 隐藏桌面图标 / 退出）
- **托盘常驻**：关闭或最小化主窗口缩到托盘，托盘图标随运行状态变色，右键菜单可启停、显示窗口、切换桌面图标、查看运行环境
- **提示音**：开始为上行琶音、停止为下行琶音，运行时实时合成，无外部音频文件
- **运行环境窗口**：展示系统版本、运行库、权限、DPI、热键注册状态与配置路径，可一键复制
- **原生 Win32 自绘界面**：GDI+ 圆角与抗锯齿绘制，原生 EDIT / COMBOBOX / BUTTON 子控件，单文件约 524KB

## 下载安装

在本仓库 **Releases** 页下载 `v2.2.0` 附件：

| 项目 | 说明 |
|---|---|
| 附件名 | `AutoScroll-Rust-v2.2.0.exe`（中文全称「自动滚轮-Rust.exe」；因 GitHub 附件名会剥离中文，发布采用 ASCII 名称） |
| 体积 / SHA-256 | 536,576 字节；`9aa873777f6145501914da8c459fda121221547ad899bff3f4efe8c3c9079371` |
| 运行环境 | Windows 10 / 11（x64）；无需 .NET、无需安装运行库 |
| 使用方式 | 双击运行，同意 UAC 提权；内嵌图标与 `requireAdministrator` 清单。拷贝到其他 Win10/11 电脑即可使用，不带 ini 时按默认参数运行 |

## 使用方法

1. 双击 `自动滚轮-Rust.exe`，同意 UAC 提权。
2. 点「开始」或按 **F8**：立即开始连续触发；点「停止」或按 **F10**：立即停止。
3. 触发内容在下拉框「向上滚 / 向下滚 / 滚轮按下（中键单击）」间切换，默认「向下滚」，运行中修改下一拍立即生效。
4. 触发间隔默认 **50 毫秒**（10–10000 毫秒）；运行中输入合法值立即生效，失焦 / 回车时保存；非法值恢复为上次有效值并提示。
5. 开始 / 停止热键：点输入框后直接按键录制；Esc 取消；两键不能相同，冲突会自动回退默认。
6. 「桌面图标」复选框控制悬浮小窗显示；「提示音」勾选时试听。
7. 「运行环境 ›」查看系统与运行状态，Esc 或「关闭」退出。
8. 配置文件为 exe 同目录的 `AutoScroll.ini`（删掉即恢复默认，键名与 C# 版完全一致，可共用旧配置）。

## 构建

环境要求：Rust 工具链（stable，`x86_64-pc-windows-gnu` 目标，仅依赖 `windows-sys 0.101`）、MSYS2 binutils（`as.exe` 用于 raw-dylib，`windres.exe` 用于编译图标与清单资源）。

```bat
build.cmd
```

脚本会编译 release 并把主程序、控制台自检版拷回项目目录，输出 `自动滚轮-Rust.exe` 与 `自动滚轮-Rust-自检.exe`。

`build.cmd` 默认使用系统 PATH 中的 `cargo` 与 `windres`；也可设置环境变量 `WB_DEPEND` 指向自定义工具链根目录（内含 `rustup\`、`cargo\`、`tools\msys2-binutils\`），脚本会据此配置 `RUSTUP_HOME`、`CARGO_HOME`、`PATH`，并将 `CARGO_TARGET_DIR` 默认设为该目录下的 `build\autoscroll`。

> 若使用 GNU 工具链且项目路径含中文，请将 `CARGO_TARGET_DIR` 设为纯 ASCII 目录：`dlltool.exe` 无法正确处理中文路径下的导入库生成。
>
> 若环境中没有 `windres`，`build.rs` 会告警并跳过图标 / 清单嵌入，程序仍可运行：运行时自动启用 DPI 感知、视觉样式、运行时图标，未提权时弹窗引导 `runas` 重启。

## 自检

| 命令 | 用途 |
|---|---|
| `自动滚轮-Rust-自检.exe`（或 `自动滚轮-Rust.exe --selftest`，需管理员终端） | 环境与热键探测、提示音 WAV 校验、20ms / 50ms 干跑调度精度、停止响应与资源清理；报告写入项目目录 `selftest.txt` |
| `cargo test` | 11 项单元测试：INI 兼容解析 / 往返、热键文案、WAV 结构与波形、INPUT 结构大小、动作到 SendInput 序列映射、间隔钳制 |

## 项目结构

| 路径 | 说明 |
|---|---|
| `src/main.rs` | GUI 入口：`--selftest`、单实例互斥、提权检测与 `runas` 引导、异常兜底 |
| `src/bin/selftest.rs` | 控制台自检入口 |
| `src/config.rs` | `AutoScroll.ini` 读写（键名、取值、容错、原子写入与 C# 版一致） |
| `src/core/engine.rs` | 注入引擎：`SendInput`（滚轮 ±120 / 中键按下+抬起）、QPC 补偿、热改间隔/动作、干跑与回放校验 |
| `src/ui/` | 主窗口自绘与原生子控件、桌面悬浮图标、运行环境窗口、配色与绘制工具 |
| `src/platform/` | 提权、剪贴板、DPI、图标、注册表读取、状态图标、互斥体等平台封装 |
| `src/sound.rs` / `src/hotkey_text.rs` / `src/crashlog.rs` / `src/env_report.rs` | 提示音合成、热键文案、崩溃日志、运行环境检测 |
| `app.ico` / `app.rc` / `AutoScroll.manifest` | 图标、资源脚本与清单（主程序嵌入） |
| `build.rs` / `build.cmd` | 资源编译与一键构建 |
| `.gitignore` | 排除本机 ini、运行产物、编译目录与 `*.exe`（编译结果走 Release，不进仓库） |
| `LICENSE` | MIT 许可证 |

## 与原 C# 版的差异

| 项 | C# 版（自动滚轮-C#） | Rust 版（自动滚轮-Rust） |
|---|---|---|
| 运行环境 | .NET Framework 4.0+（Win7–11） | 静态链接单文件，**仅保证 Win10 / 11** |
| 可执行文件 | 约 96 KB | 约 524 KB（LTO + strip），仍无外部运行库依赖 |
| 界面实现 | WinForms 自绘 + 原生子控件 | Win32 双缓冲自绘 + 原生 EDIT / COMBOBOX / BUTTON；布局、配色、文案一致 |
| 视觉样式 | .NET 自动启用 | 清单声明 comctl32 v6，缺失时运行时 `CreateActCtxW` 兜底 |
| 环境窗口运行库行 | `.NET Framework` 版本 | 改为 Rust 静态链接运行库说明 |
| 悬浮图标 Tooltip / 菜单 | WinForms `ToolTip` / `ContextMenuStrip` | 原生 `tooltips_class32` 与弹出菜单，文案与行为一致 |
| 工具链 | Windows 自带 `csc.exe` | rustup GNU 工具链 + MSYS2 binutils，target 目录须为英文路径 |

未发现因 Win32 API 语义导致的功能差异：`RegisterHotKey`、`SendInput`、`timeBeginPeriod`、QPC、`PlaySoundW`、`Shell_NotifyIconW`、`CreateMutexW` 与界面逻辑均沿用同一套系统接口逐项移植。

## 已知边界

- 仅保证 Windows 10 / 11（Rust 1.101 与 `windows-sys 0.101` 不再支持 Win7 / 8）。
- 真实 UAC 提权启动、提权后物理热键对前台管理员窗口生效、托盘与悬浮图标右键菜单及 Tooltip 的点击手感、真实滚轮 / 中键注入到目标窗口的效果，需在本机实测确认。
- 热键为全局注册：被其他程序占用时界面会提示不可用，请在界面改绑其他热键。

## 许可协议

本项目采用 [MIT License](LICENSE) 许可。
