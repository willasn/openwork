use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::thread::sleep;
use std::time::Duration;

use enigo::{Axis, Button, Direction, Enigo, Key, Keyboard, Mouse, Settings};
use image::{DynamicImage, ImageFormat, imageops::FilterType};
use serde_json::Value;
use xcap::{Monitor, Window};

use crate::db::Db;
use crate::models::{KEY_COMPUTER_CONTROL_ENABLED, new_id};

pub const READ_TOOLS: &[&str] = &["screen_capture", "window_list"];
pub const INPUT_TOOLS: &[&str] = &[
    "window_focus",
    "mouse_move",
    "mouse_click",
    "mouse_drag",
    "mouse_scroll",
    "key_press",
    "type_text",
];

const KEEP_NATIVE_LONG_SIDE: u32 = 2000;
const TARGET_LONG_SIDE: u32 = 1600;
const MAX_IMAGE_BYTES: usize = 4 * 1024 * 1024;
const MAX_WINDOWS: usize = 60;
const MAX_SCREENSHOTS: usize = 30;
const MAX_TYPE_CHARS: usize = 4000;

pub struct ComputerImage {
    pub mime: &'static str,
    pub bytes: Vec<u8>,
}

pub struct ComputerOutput {
    pub text: String,
    pub image: Option<ComputerImage>,
}

impl ComputerOutput {
    fn text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            image: None,
        }
    }
}

pub fn is_tool(name: &str) -> bool {
    READ_TOOLS.contains(&name) || INPUT_TOOLS.contains(&name)
}

pub fn is_input_tool(name: &str) -> bool {
    INPUT_TOOLS.contains(&name)
}

pub fn enabled(db: &Db) -> bool {
    let Ok(Some(value)) = db.get_setting(KEY_COMPUTER_CONTROL_ENABLED) else {
        return false;
    };
    value.trim().eq_ignore_ascii_case("true")
}

// 最近一次截屏的显示尺寸，用于把模型基于截图的坐标换算回屏幕坐标。
fn capture_frames() -> &'static Mutex<HashMap<u32, (u32, u32)>> {
    static FRAMES: OnceLock<Mutex<HashMap<u32, (u32, u32)>>> = OnceLock::new();
    FRAMES.get_or_init(|| Mutex::new(HashMap::new()))
}

struct Input {
    enigo: Enigo,
}

impl Input {
    fn new() -> Result<Self, String> {
        let settings = Settings {
            open_prompt_to_get_permissions: false,
            ..Settings::default()
        };
        let enigo = Enigo::new(&settings)
            .map_err(|error| format!("无法初始化输入控制：{error}（可能缺少辅助功能或输入监控权限）"))?;
        Ok(Self { enigo })
    }

    fn move_pointer(&mut self, x: i32, y: i32) -> Result<(), String> {
        #[cfg(target_os = "windows")]
        {
            let _ = &mut self.enigo;
            let ok = unsafe { windows_ffi::SetCursorPos(x, y) };
            if ok == 0 {
                return Err(format!("移动鼠标失败（目标屏幕坐标 {x}, {y}）"));
            }
            Ok(())
        }
        #[cfg(not(target_os = "windows"))]
        {
            self.enigo
                .move_mouse(x, y, enigo::Coordinate::Abs)
                .map_err(input_error)
        }
    }

    fn press(&mut self, button: Button, direction: Direction) -> Result<(), String> {
        self.enigo.button(button, direction).map_err(input_error)
    }

    fn click(&mut self, button: Button) -> Result<(), String> {
        self.enigo
            .button(button, Direction::Click)
            .map_err(input_error)
    }

    fn scroll(&mut self, amount: i32, axis: Axis) -> Result<(), String> {
        self.enigo.scroll(amount, axis).map_err(input_error)
    }

    fn tap_combo(&mut self, keys: &[Key]) -> Result<(), String> {
        let Some((main, modifiers)) = keys.split_last() else {
            return Err("按键为空".to_string());
        };
        for modifier in modifiers {
            self.enigo
                .key(modifier.clone(), Direction::Press)
                .map_err(input_error)?;
        }
        let result = self
            .enigo
            .key(main.clone(), Direction::Click)
            .map_err(input_error);
        for modifier in modifiers.iter().rev() {
            let _ = self.enigo.key(modifier.clone(), Direction::Release);
        }
        result
    }

    fn type_line(&mut self, text: &str) -> Result<(), String> {
        self.enigo.text(text).map_err(input_error)
    }

    fn location(&self) -> Option<(i32, i32)> {
        self.enigo.location().ok()
    }
}

fn input_error(error: impl std::fmt::Display) -> String {
    format!("输入模拟失败：{error}（请检查系统辅助功能或输入监控权限）")
}

#[cfg(target_os = "windows")]
#[allow(non_snake_case)]
mod windows_ffi {
    #[link(name = "user32")]
    unsafe extern "system" {
        pub fn SetForegroundWindow(hwnd: isize) -> i32;
        pub fn ShowWindow(hwnd: isize, cmd: i32) -> i32;
        pub fn IsIconic(hwnd: isize) -> i32;
        pub fn keybd_event(vk: u8, scan: u8, flags: u32, extra: usize);
        pub fn SetCursorPos(x: i32, y: i32) -> i32;
    }
}

#[derive(Clone)]
struct Screen {
    index: u32,
    primary: bool,
    name: String,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    monitor: Monitor,
}

fn screens() -> Result<Vec<Screen>, String> {
    let mut raw = Monitor::all().map_err(|error| format!("读取显示器信息失败：{error}"))?;
    raw.sort_by_key(|monitor| {
        let primary = monitor.is_primary().unwrap_or(false);
        (
            if primary { 0 } else { 1 },
            monitor.x().unwrap_or(0),
            monitor.y().unwrap_or(0),
        )
    });
    if raw.is_empty() {
        return Err("未检测到可用显示器".to_string());
    }
    Ok(raw
        .into_iter()
        .enumerate()
        .map(|(offset, monitor)| {
            let primary = monitor.is_primary().unwrap_or(false);
            let name = monitor
                .friendly_name()
                .ok()
                .filter(|name| !name.trim().is_empty() && !name.starts_with("Unknown Monitor"))
                .or_else(|| monitor.name().ok().filter(|name| !name.trim().is_empty()))
                .unwrap_or_else(|| "显示器".to_string());
            Screen {
                index: (offset + 1) as u32,
                primary,
                name,
                x: monitor.x().unwrap_or(0),
                y: monitor.y().unwrap_or(0),
                width: monitor.width().unwrap_or(0),
                height: monitor.height().unwrap_or(0),
                monitor,
            }
        })
        .collect())
}

fn select_screen(monitor: Option<u32>) -> Result<(Vec<Screen>, Screen), String> {
    let all = screens()?;
    let want = monitor.unwrap_or(1).max(1);
    let Some(screen) = all.iter().find(|screen| screen.index == want).cloned() else {
        return Err(format!(
            "显示器编号 {want} 不存在（当前共 {} 个显示器，1 为主显示器）",
            all.len()
        ));
    };
    Ok((all, screen))
}

fn to_screen_point(monitor: Option<u32>, x: f64, y: f64) -> Result<(i32, i32), String> {
    let (_, screen) = select_screen(monitor)?;
    if screen.width == 0 || screen.height == 0 {
        return Err("显示器尺寸无效".to_string());
    }
    let frame = capture_frames()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .get(&screen.index)
        .copied();
    let frame_w = frame
        .map(|value| value.0)
        .filter(|value| *value > 0)
        .unwrap_or(screen.width) as f64;
    let frame_h = frame
        .map(|value| value.1)
        .filter(|value| *value > 0)
        .unwrap_or(screen.height) as f64;
    let rel_x = (x / frame_w * screen.width as f64).clamp(0.0, (screen.width - 1) as f64);
    let rel_y = (y / frame_h * screen.height as f64).clamp(0.0, (screen.height - 1) as f64);
    Ok((
        screen.x + rel_x.round() as i32,
        screen.y + rel_y.round() as i32,
    ))
}

fn clean_app_name(raw: &str) -> String {
    let trimmed = raw.trim();
    let base = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed);
    base.strip_suffix(".exe")
        .or_else(|| base.strip_suffix(".EXE"))
        .unwrap_or(base)
        .trim()
        .to_string()
}

fn focused_window_note() -> String {
    let Ok(windows) = Window::all() else {
        return "当前焦点窗口：未知".to_string();
    };
    for window in windows {
        if window.is_focused().unwrap_or(false) {
            let app = clean_app_name(&window.app_name().unwrap_or_default());
            let title = window.title().unwrap_or_default();
            let label = match (app.is_empty(), title.trim().is_empty()) {
                (false, false) => format!("{app} - {}", title.trim()),
                (false, true) => app,
                (true, false) => title.trim().to_string(),
                _ => String::new(),
            };
            if !label.is_empty() {
                return format!("当前焦点窗口：{label}");
            }
            break;
        }
    }
    "当前焦点窗口：未知".to_string()
}

fn pointer_note(screen: &Screen, frame: (u32, u32)) -> String {
    let Some((pointer_x, pointer_y)) = Input::new().ok().and_then(|input| input.location()) else {
        return "鼠标位置未知".to_string();
    };
    let rel_x =
        (pointer_x - screen.x) as f64 * frame.0 as f64 / screen.width.max(1) as f64;
    let rel_y =
        (pointer_y - screen.y) as f64 * frame.1 as f64 / screen.height.max(1) as f64;
    if rel_x >= 0.0 && rel_y >= 0.0 && rel_x <= frame.0 as f64 && rel_y <= frame.1 as f64 {
        format!("鼠标当前在截图坐标 ({:.0}, {:.0})", rel_x, rel_y)
    } else {
        "鼠标不在该显示器范围内".to_string()
    }
}

fn screen_capture(monitor_arg: Option<u32>) -> Result<ComputerOutput, String> {
    let (all, screen) = select_screen(monitor_arg)?;
    let native = screen
        .monitor
        .capture_image()
        .map_err(|error| format!("截屏失败：{error}（可能缺少屏幕录制权限）"))?;
    let (native_w, native_h) = native.dimensions();
    if native_w == 0 || native_h == 0 {
        return Err("截屏失败：图像为空".to_string());
    }
    let long_side = native_w.max(native_h);
    let mut factor = if long_side <= KEEP_NATIVE_LONG_SIDE {
        1
    } else {
        long_side.div_ceil(TARGET_LONG_SIDE)
    };
    let encode_once = |factor: u32| -> Result<(u32, u32, DynamicImage, Vec<u8>), String> {
        let shown_w = (native_w / factor).max(1);
        let shown_h = (native_h / factor).max(1);
        let base = DynamicImage::ImageRgba8(native.clone());
        let img = if factor == 1 {
            base
        } else {
            base.resize_exact(shown_w, shown_h, FilterType::Triangle)
        };
        let mut buf = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut buf), ImageFormat::Png)
            .map_err(|error| format!("截图编码失败：{error}"))?;
        Ok((shown_w, shown_h, img, buf))
    };
    let (shown_w, shown_h, bytes, mime) = loop {
        let (shown_w, shown_h, img, png) = encode_once(factor)?;
        if png.len() <= MAX_IMAGE_BYTES {
            break (shown_w, shown_h, png, "image/png");
        }
        if factor >= 8 {
            let mut jpeg = Vec::new();
            let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 82);
            encoder
                .encode_image(&img.to_rgb8())
                .map_err(|error| format!("截图编码失败：{error}"))?;
            break (shown_w, shown_h, jpeg, "image/jpeg");
        }
        factor *= 2;
    };
    capture_frames()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .insert(screen.index, (shown_w, shown_h));

    let display_list = all
        .iter()
        .map(|item| {
            format!(
                "显示器{}（{}{}×{}）",
                item.index,
                if item.primary { "主屏，" } else { "" },
                item.width,
                item.height
            )
        })
        .collect::<Vec<_>>()
        .join("、");
    let scale_note = if factor > 1 {
        format!(
            "原图 {native_w}×{native_h}，为便于查看缩小为 {shown_w}×{shown_h}；鼠标工具直接使用截图坐标并自动换算，无需手动乘系数"
        )
    } else {
        "与屏幕像素一一对应".to_string()
    };
    let text = format!(
        "已截取显示器 {}（{}，{}×{}）。截图尺寸 {}×{}（{}）。\n\
        坐标方式：点击、移动等鼠标工具请直接使用本截图坐标，并传入 monitor={}（主屏可省略）。\n\
        当前显示器：{}。\n{}；{}。",
        screen.index,
        screen.name,
        screen.width,
        screen.height,
        shown_w,
        shown_h,
        scale_note,
        screen.index,
        display_list,
        focused_window_note(),
        pointer_note(&screen, (shown_w, shown_h)),
    );
    Ok(ComputerOutput {
        text,
        image: Some(ComputerImage { mime, bytes }),
    })
}

fn window_list() -> Result<ComputerOutput, String> {
    let windows = Window::all().map_err(|error| format!("读取窗口列表失败：{error}"))?;
    let mut lines = Vec::new();
    for window in windows {
        if lines.len() >= MAX_WINDOWS {
            break;
        }
        let title = window.title().unwrap_or_default();
        let app = clean_app_name(&window.app_name().unwrap_or_default());
        if title.trim().is_empty() && app.is_empty() {
            continue;
        }
        let Ok(id) = window.id() else {
            continue;
        };
        let minimized = window.is_minimized().unwrap_or(false);
        let geometry = if minimized {
            "已最小化".to_string()
        } else {
            let x = window.x().unwrap_or(0);
            let y = window.y().unwrap_or(0);
            let width = window.width().unwrap_or(0);
            let height = window.height().unwrap_or(0);
            format!("位置=({x},{y}) 尺寸={width}×{height}")
        };
        let mut flags = Vec::new();
        if window.is_focused().unwrap_or(false) {
            flags.push("当前焦点");
        }
        let flags_text = if flags.is_empty() {
            String::new()
        } else {
            format!(" | {}", flags.join("、"))
        };
        lines.push(format!(
            "- id={id} | 应用={app} | 标题={} | {geometry}{flags_text}",
            title.trim(),
        ));
    }
    let body = if lines.is_empty() {
        "（没有可见的顶层窗口）".to_string()
    } else {
        lines.join("\n")
    };
    Ok(ComputerOutput::text(format!(
        "窗口列表（id 可用于 window_focus，共 {} 个）：\n{body}",
        lines.len()
    )))
}

fn window_focus(id_arg: Option<u32>, title_arg: Option<String>) -> Result<ComputerOutput, String> {
    let title = title_arg
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty());
    if id_arg.is_none() && title.is_none() {
        return Err("window_focus 需要 id 或 title 参数".to_string());
    }
    let windows = Window::all().map_err(|error| format!("读取窗口列表失败：{error}"))?;
    let target = if let Some(id) = id_arg {
        windows
            .into_iter()
            .find(|window| window.id().ok() == Some(id))
            .ok_or_else(|| format!("未找到 id={id} 的窗口，请先用 window_list 查看最新列表"))?
    } else {
        let title = title.unwrap_or_default();
        let mut exact = None;
        let mut partial = None;
        for window in windows {
            let Ok(current) = window.title() else {
                continue;
            };
            let lower = current.to_ascii_lowercase();
            if lower == title {
                exact = Some(window);
                break;
            }
            if partial.is_none() && lower.contains(&title) {
                partial = Some(window);
            }
        }
        exact
            .or(partial)
            .ok_or_else(|| format!("未找到标题包含「{title}」的窗口，请先用 window_list 查看最新列表"))?
    };
    let id = target
        .id()
        .map_err(|error| format!("读取窗口 id 失败：{error}"))?;
    let pid = target.pid().unwrap_or(0);
    let app = clean_app_name(&target.app_name().unwrap_or_default());
    let title_now = target.title().unwrap_or_default();
    focus_window_native(id, pid)?;
    sleep(Duration::from_millis(150));
    Ok(ComputerOutput::text(format!(
        "已激活窗口：{app} - {}（id={id}），建议随后 screen_capture 确认界面。",
        title_now.trim()
    )))
}

#[cfg(target_os = "windows")]
fn focus_window_native(id: u32, _pid: u32) -> Result<(), String> {
    let hwnd = id as isize;
    unsafe {
        if windows_ffi::IsIconic(hwnd) != 0 {
            windows_ffi::ShowWindow(hwnd, 9);
        }
        // 轻按一次 Alt 解除前台锁定，让 SetForegroundWindow 对后台进程也生效。
        windows_ffi::keybd_event(0x12, 0, 0, 0);
        let ok = windows_ffi::SetForegroundWindow(hwnd);
        windows_ffi::keybd_event(0x12, 0, 0x0002, 0);
        if ok == 0 {
            return Err("系统拒绝将该窗口置前（窗口可能需要管理员权限；也可先点击它后再试）".to_string());
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn focus_window_native(_id: u32, pid: u32) -> Result<(), String> {
    if pid == 0 {
        return Err("无法定位窗口所属进程".to_string());
    }
    let script = format!(
        "tell application \"System Events\" to set frontmost of (first process whose unix id is {pid}) to true"
    );
    let output = std::process::Command::new("osascript")
        .args(["-e", &script])
        .output()
        .map_err(|error| format!("调用 osascript 失败：{error}"))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(format!(
            "激活窗口失败：{detail}（请确认已授予辅助功能权限）"
        ));
    }
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn focus_window_native(id: u32, _pid: u32) -> Result<(), String> {
    let output = std::process::Command::new("xdotool")
        .args(["windowactivate", "--sync", &id.to_string()])
        .output()
        .map_err(|_| "激活窗口需要 xdotool，请先安装或改用 key_press alt+tab".to_string())?;
    if !output.status.success() {
        return Err(format!(
            "激活窗口失败，可尝试 key_press alt+tab：{}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

fn arg_f64(args: &Value, key: &str) -> Option<f64> {
    let value = args.get(key)?;
    value
        .as_f64()
        .or_else(|| value.as_i64().map(|number| number as f64))
        .or_else(|| {
            value
                .as_str()
                .and_then(|text| text.trim().parse::<f64>().ok())
        })
}

fn arg_u32(args: &Value, key: &str) -> Option<u32> {
    let value = args.get(key)?;
    value
        .as_u64()
        .or_else(|| value.as_f64().filter(|number| *number >= 0.0).map(|number| number as u64))
        .or_else(|| {
            value
                .as_str()
                .and_then(|text| text.trim().parse::<u64>().ok())
        })
        .map(|number| number as u32)
}

fn arg_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

fn parse_button(value: Option<&str>) -> Result<Button, String> {
    match value.map(|text| text.trim().to_ascii_lowercase()).as_deref() {
        None | Some("") | Some("left") => Ok(Button::Left),
        Some("right") => Ok(Button::Right),
        Some("middle") => Ok(Button::Middle),
        Some(other) => Err(format!("不支持的鼠标按键：{other}（可选 left、right、middle）")),
    }
}

fn modifier_key(name: &str) -> Option<Key> {
    match name {
        "ctrl" | "control" => Some(Key::Control),
        "shift" => Some(Key::Shift),
        "alt" | "option" => Some(Key::Alt),
        "meta" | "cmd" | "command" | "win" | "windows" | "super" => Some(Key::Meta),
        _ => None,
    }
}

fn parse_platform_key(name: &str) -> Option<Key> {
    match name {
        #[cfg(any(target_os = "windows", all(unix, not(target_os = "macos"))))]
        "printscreen" | "prtsc" => Some(Key::PrintScr),
        #[cfg(any(target_os = "windows", all(unix, not(target_os = "macos"))))]
        "pause" => Some(Key::Pause),
        _ => None,
    }
}

fn parse_key(name: &str) -> Option<Key> {
    let lower = name.trim().to_ascii_lowercase();
    let key = match lower.as_str() {
        "enter" | "return" => Key::Return,
        "esc" | "escape" => Key::Escape,
        "tab" => Key::Tab,
        "space" => Key::Space,
        "backspace" => Key::Backspace,
        "delete" | "del" => Key::Delete,
        "up" | "arrowup" => Key::UpArrow,
        "down" | "arrowdown" => Key::DownArrow,
        "left" | "arrowleft" => Key::LeftArrow,
        "right" | "arrowright" => Key::RightArrow,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" | "pgup" => Key::PageUp,
        "pagedown" | "pgdn" => Key::PageDown,
        #[cfg(any(target_os = "windows", all(unix, not(target_os = "macos"))))]
        "insert" | "ins" => Key::Insert,
        "capslock" => Key::CapsLock,
        "f1" => Key::F1,
        "f2" => Key::F2,
        "f3" => Key::F3,
        "f4" => Key::F4,
        "f5" => Key::F5,
        "f6" => Key::F6,
        "f7" => Key::F7,
        "f8" => Key::F8,
        "f9" => Key::F9,
        "f10" => Key::F10,
        "f11" => Key::F11,
        "f12" => Key::F12,
        _ => {
            if let Some(key) = parse_platform_key(&lower) {
                return Some(key);
            }
            let mut chars = name.trim().chars();
            let first = chars.next()?;
            if chars.next().is_some() {
                return None;
            }
            Key::Unicode(first.to_ascii_lowercase())
        }
    };
    Some(key)
}

fn parse_combo(raw: &str) -> Result<(Vec<Key>, String), String> {
    let tokens: Vec<&str> = raw
        .split('+')
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .collect();
    if tokens.is_empty() {
        return Err("key_press 的 keys 不能为空".to_string());
    }
    let mut modifiers: Vec<Key> = Vec::new();
    let mut seen_modifiers: Vec<String> = Vec::new();
    let mut main: Option<Key> = None;
    let total = tokens.len();
    for (offset, token) in tokens.iter().enumerate() {
        let lower = token.to_ascii_lowercase();
        let is_last = offset + 1 == total;
        if let Some(modifier) = modifier_key(&lower) {
            if is_last && main.is_none() {
                main = Some(modifier);
            } else if !seen_modifiers.contains(&lower) {
                seen_modifiers.push(lower);
                modifiers.push(modifier);
            }
            continue;
        }
        if main.is_some() {
            return Err(format!(
                "一次只支持一个主键，收到：{raw}；组合键用 + 连接，例如 ctrl+shift+s"
            ));
        }
        main = Some(
            parse_key(token).ok_or_else(|| format!("不认识的按键：{token}（示例：enter、esc、ctrl+c、ctrl+shift+s、f5）"))?,
        );
    }
    let Some(main) = main else {
        return Err(format!("不认识的按键：{raw}"));
    };
    let mut keys = modifiers;
    keys.push(main);
    Ok((keys, tokens.join("+")))
}

fn mouse_move(args: &Value) -> Result<ComputerOutput, String> {
    let x = arg_f64(args, "x").ok_or_else(|| "mouse_move 缺少 x 参数".to_string())?;
    let y = arg_f64(args, "y").ok_or_else(|| "mouse_move 缺少 y 参数".to_string())?;
    let (screen_x, screen_y) = to_screen_point(arg_u32(args, "monitor"), x, y)?;
    let mut input = Input::new()?;
    input.move_pointer(screen_x, screen_y)?;
    sleep(Duration::from_millis(20));
    Ok(ComputerOutput::text(format!(
        "鼠标已移动到截图坐标 ({}, {})。",
        x.round() as i64,
        y.round() as i64
    )))
}

fn mouse_click(args: &Value) -> Result<ComputerOutput, String> {
    let button = parse_button(arg_str(args, "button"))?;
    let count = arg_u32(args, "count").unwrap_or(1).clamp(1, 3);
    let mut input = Input::new()?;
    let target = match (arg_f64(args, "x"), arg_f64(args, "y")) {
        (Some(x), Some(y)) => {
            let (screen_x, screen_y) = to_screen_point(arg_u32(args, "monitor"), x, y)?;
            input.move_pointer(screen_x, screen_y)?;
            sleep(Duration::from_millis(40));
            Some((x.round() as i64, y.round() as i64))
        }
        (None, None) => None,
        _ => return Err("mouse_click 的 x 与 y 需同时提供，或同时省略".to_string()),
    };
    for index in 0..count {
        input.click(button.clone())?;
        if index + 1 < count {
            sleep(Duration::from_millis(70));
        }
    }
    sleep(Duration::from_millis(60));
    let label = match button {
        Button::Left => "左键",
        Button::Right => "右键",
        Button::Middle => "中键",
        _ => "鼠标",
    };
    let action = if count == 1 {
        format!("单击{label}")
    } else {
        format!("{count} 连击{label}")
    };
    Ok(ComputerOutput::text(match target {
        Some((x, y)) => format!("已在截图坐标 ({x}, {y}) {action}。"),
        None => format!("已在当前位置{action}。"),
    }))
}

fn mouse_scroll(args: &Value) -> Result<ComputerOutput, String> {
    let raw_amount = arg_f64(args, "amount")
        .ok_or_else(|| "mouse_scroll 缺少 amount 参数".to_string())?
        .round() as i32;
    let amount = raw_amount.clamp(-50, 50);
    if amount == 0 {
        return Err("mouse_scroll 的 amount 不能为 0".to_string());
    }
    let axis = match arg_str(args, "axis")
        .map(|value| value.trim().to_ascii_lowercase())
        .as_deref()
    {
        None | Some("") | Some("vertical") | Some("v") => Axis::Vertical,
        Some("horizontal") | Some("h") => Axis::Horizontal,
        Some(other) => {
            return Err(format!(
                "不支持的滚动方向：{other}（可选 vertical、horizontal）"
            ));
        }
    };
    let mut input = Input::new()?;
    if let (Some(x), Some(y)) = (arg_f64(args, "x"), arg_f64(args, "y")) {
        let (screen_x, screen_y) = to_screen_point(arg_u32(args, "monitor"), x, y)?;
        input.move_pointer(screen_x, screen_y)?;
        sleep(Duration::from_millis(30));
    }
    input.scroll(amount, axis.clone())?;
    sleep(Duration::from_millis(60));
    let direction = match axis {
        Axis::Vertical if amount > 0 => "向下",
        Axis::Vertical => "向上",
        _ if amount > 0 => "向右",
        _ => "向左",
    };
    Ok(ComputerOutput::text(format!(
        "已{direction}滚动 {} 格。",
        amount.abs()
    )))
}

fn mouse_drag(args: &Value) -> Result<ComputerOutput, String> {
    let from_x = arg_f64(args, "from_x").ok_or_else(|| "mouse_drag 缺少 from_x 参数".to_string())?;
    let from_y = arg_f64(args, "from_y").ok_or_else(|| "mouse_drag 缺少 from_y 参数".to_string())?;
    let to_x = arg_f64(args, "to_x").ok_or_else(|| "mouse_drag 缺少 to_x 参数".to_string())?;
    let to_y = arg_f64(args, "to_y").ok_or_else(|| "mouse_drag 缺少 to_y 参数".to_string())?;
    let button = parse_button(arg_str(args, "button"))?;
    let duration = arg_u32(args, "duration_ms").unwrap_or(350).clamp(80, 5000);
    let monitor = arg_u32(args, "monitor");
    let (start_x, start_y) = to_screen_point(monitor, from_x, from_y)?;
    let (end_x, end_y) = to_screen_point(monitor, to_x, to_y)?;
    let mut input = Input::new()?;
    input.move_pointer(start_x, start_y)?;
    sleep(Duration::from_millis(50));
    input.press(button.clone(), Direction::Press)?;
    sleep(Duration::from_millis(40));
    let steps = (duration / 20).max(6);
    let mut move_result = Ok(());
    for step in 1..=steps {
        let ratio = step as f64 / steps as f64;
        let point_x = start_x as f64 + (end_x - start_x) as f64 * ratio;
        let point_y = start_y as f64 + (end_y - start_y) as f64 * ratio;
        if let Err(error) = input.move_pointer(point_x.round() as i32, point_y.round() as i32) {
            move_result = Err(error);
            break;
        }
        sleep(Duration::from_millis((duration / steps).max(5) as u64));
    }
    let release_result = input.press(button, Direction::Release);
    move_result?;
    release_result?;
    sleep(Duration::from_millis(60));
    Ok(ComputerOutput::text(format!(
        "已从截图坐标 ({}, {}) 拖拽到 ({}, {})。",
        from_x.round() as i64,
        from_y.round() as i64,
        to_x.round() as i64,
        to_y.round() as i64
    )))
}

fn key_press(args: &Value) -> Result<ComputerOutput, String> {
    let raw = arg_str(args, "keys")
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "key_press 缺少 keys 参数".to_string())?;
    let count = arg_u32(args, "count").unwrap_or(1).clamp(1, 20);
    let (keys, label) = parse_combo(raw)?;
    let mut input = Input::new()?;
    for index in 0..count {
        input.tap_combo(&keys)?;
        if index + 1 < count {
            sleep(Duration::from_millis(60));
        }
    }
    sleep(Duration::from_millis(50));
    let suffix = if count > 1 {
        format!(" ×{count}")
    } else {
        String::new()
    };
    Ok(ComputerOutput::text(format!("已按键：{label}{suffix}。")))
}

fn type_text(args: &Value) -> Result<ComputerOutput, String> {
    let text = arg_str(args, "text").ok_or_else(|| "type_text 缺少 text 参数".to_string())?;
    if text.is_empty() {
        return Err("type_text 的 text 不能为空".to_string());
    }
    let char_count = text.chars().count();
    if char_count > MAX_TYPE_CHARS {
        return Err(format!("type_text 单次最多输入 {MAX_TYPE_CHARS} 个字符"));
    }
    let mut input = Input::new()?;
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    for (index, line) in normalized.split('\n').enumerate() {
        if index > 0 {
            input.tap_combo(&[Key::Return])?;
        }
        if !line.is_empty() {
            input.type_line(line)?;
        }
        sleep(Duration::from_millis(15));
    }
    sleep(Duration::from_millis(50));
    let preview: String = text.chars().take(60).collect();
    Ok(ComputerOutput::text(format!(
        "已输入 {char_count} 个字符：{}{}",
        preview.replace('\n', "\\n"),
        if char_count > 60 { "…" } else { "" }
    )))
}

pub fn execute(tool: &str, args: &Value) -> Result<ComputerOutput, String> {
    match tool {
        "screen_capture" => screen_capture(arg_u32(args, "monitor")),
        "window_list" => window_list(),
        "window_focus" => window_focus(arg_u32(args, "id"), arg_str(args, "title").map(str::to_string)),
        "mouse_move" => mouse_move(args),
        "mouse_click" => mouse_click(args),
        "mouse_drag" => mouse_drag(args),
        "mouse_scroll" => mouse_scroll(args),
        "key_press" => key_press(args),
        "type_text" => type_text(args),
        other => Err(format!("未知的电脑控制工具：{other}")),
    }
}

pub fn summarize(tool: &str, args: &Value) -> String {
    let num = |key: &str| {
        arg_f64(args, key)
            .map(|value| (value.round() as i64).to_string())
            .unwrap_or_else(|| "?".to_string())
    };
    let text = match tool {
        "screen_capture" => format!("截屏 显示器={}", arg_u32(args, "monitor").unwrap_or(1)),
        "window_list" => "列出窗口".to_string(),
        "window_focus" => match (arg_u32(args, "id"), arg_str(args, "title")) {
            (Some(id), _) => format!("激活窗口 id={id}"),
            (None, Some(title)) => {
                let preview: String = title.chars().take(30).collect();
                format!("激活窗口「{preview}」")
            }
            _ => "激活窗口".to_string(),
        },
        "mouse_move" => format!("移动鼠标到 ({}, {})", num("x"), num("y")),
        "mouse_click" => {
            let button = match arg_str(args, "button")
                .map(|value| value.trim().to_ascii_lowercase())
                .as_deref()
            {
                Some("right") => "右键",
                Some("middle") => "中键",
                _ => "左键",
            };
            let count = arg_u32(args, "count").unwrap_or(1).clamp(1, 3);
            let times = if count > 1 { "双击" } else { "单击" };
            match (arg_f64(args, "x"), arg_f64(args, "y")) {
                (Some(_), Some(_)) => format!("{button}{times} ({}, {})", num("x"), num("y")),
                _ => format!("{button}{times} 当前位置"),
            }
        }
        "mouse_drag" => format!(
            "拖拽 ({}, {}) → ({}, {})",
            num("from_x"),
            num("from_y"),
            num("to_x"),
            num("to_y")
        ),
        "mouse_scroll" => format!("滚动 {}", num("amount")),
        "key_press" => format!("按键 {}", arg_str(args, "keys").unwrap_or("?")),
        "type_text" => {
            let raw = arg_str(args, "text").unwrap_or("");
            let preview: String = raw.chars().take(40).collect();
            format!(
                "输入文本「{}{}」",
                preview.replace('\n', "\\n"),
                if raw.chars().count() > 40 { "…" } else { "" }
            )
        }
        other => other.to_string(),
    };
    text.chars().take(120).collect()
}

pub fn save_screenshot(root: &Path, bytes: &[u8], mime: &str) -> Result<PathBuf, String> {
    std::fs::create_dir_all(root).map_err(|error| format!("创建截图目录失败：{error}"))?;
    let ext = if mime == "image/jpeg" { "jpg" } else { "png" };
    let path = root.join(format!(
        "{}-{}.{ext}",
        chrono::Utc::now().timestamp_millis(),
        new_id()
    ));
    std::fs::write(&path, bytes).map_err(|error| format!("保存截图失败：{error}"))?;
    prune_screenshots(root, MAX_SCREENSHOTS);
    Ok(path)
}

fn prune_screenshots(root: &Path, keep: usize) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .filter(|entry| entry.path().is_file())
        .filter_map(|entry| {
            let modified = entry.metadata().ok()?.modified().ok()?;
            Some((modified, entry.path()))
        })
        .collect();
    if files.len() <= keep {
        return;
    }
    files.sort_by_key(|(modified, _)| *modified);
    let remove = files.len() - keep;
    for (_, path) in files.into_iter().take(remove) {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tool_categories_cover_all_tools() {
        for name in READ_TOOLS {
            assert!(is_tool(name));
            assert!(!is_input_tool(name));
        }
        for name in INPUT_TOOLS {
            assert!(is_tool(name));
            assert!(is_input_tool(name));
        }
        assert!(!is_tool("terminal_run"));
    }

    #[test]
    fn combo_parsing_handles_modifiers_and_named_keys() {
        let (keys, label) = parse_combo("ctrl+shift+s").unwrap();
        assert_eq!(keys.len(), 3);
        assert_eq!(label, "ctrl+shift+s");
        let (keys, _) = parse_combo("enter").unwrap();
        assert_eq!(keys.len(), 1);
        let (keys, _) = parse_combo("Alt+Tab").unwrap();
        assert_eq!(keys.len(), 2);
        assert!(parse_combo("ctrl+a+b").is_err());
        assert!(parse_combo("ctrl+nonsense").is_err());
    }

    #[test]
    fn summarize_is_readable_for_approval_dialogs() {
        assert_eq!(
            summarize("mouse_click", &json!({"x": 120.4, "y": 340, "button": "right", "count": 2})),
            "右键双击 (120, 340)"
        );
        assert_eq!(summarize("mouse_scroll", &json!({"amount": -3})), "滚动 -3");
        assert_eq!(
            summarize("type_text", &json!({"text": "你好世界"})),
            "输入文本「你好世界」"
        );
        assert_eq!(
            summarize("window_focus", &json!({"title": "记事本"})),
            "激活窗口「记事本」"
        );
    }

    #[test]
    fn enabled_follows_db_setting() {
        let db = Db::open_in_memory().unwrap();
        assert!(!enabled(&db));
        db.set_setting(KEY_COMPUTER_CONTROL_ENABLED, "true").unwrap();
        assert!(enabled(&db));
        db.set_setting(KEY_COMPUTER_CONTROL_ENABLED, "false").unwrap();
        assert!(!enabled(&db));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_list_and_capture_smoke() {
        // 只读冒烟：在当前桌面会话下应能枚举到至少一个显示器并成功截屏。
        let screens = screens().unwrap();
        assert!(!screens.is_empty());
        assert!(screens[0].width > 0 && screens[0].height > 0);
        let output = screen_capture(None).unwrap();
        assert!(output.text.contains("截图尺寸"));
        assert!(output.image.is_some());
    }
}
