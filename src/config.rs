//! 配置：TOML，全部可调（画布几何/颜色/边框/阴影/字体/徽章/触发键/快捷键）。

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// 支持 `#RGB` / `#RRGGBB` / `#RRGGBBAA`，解析失败回落 fallback。
    pub fn parse(text: &str, fallback: Rgba) -> Rgba {
        let raw = text.trim().trim_start_matches('#');
        let hex = |s: &str| u8::from_str_radix(s, 16).ok();
        match raw.len() {
            3 => {
                let mut it = raw.chars();
                let (a, b, c) = (it.next(), it.next(), it.next());
                if let (Some(a), Some(b), Some(c)) = (a, b, c) {
                    let d = |ch: char| {
                        let mut buf = [0u8; 4];
                        let s = ch.encode_utf8(&mut buf);
                        hex(&format!("{s}{s}")).unwrap_or(0)
                    };
                    return Rgba::new(d(a), d(b), d(c), 255);
                }
                fallback
            }
            6 => match (hex(&raw[0..2]), hex(&raw[2..4]), hex(&raw[4..6])) {
                (Some(r), Some(g), Some(b)) => Rgba::new(r, g, b, 255),
                _ => fallback,
            },
            8 => match (
                hex(&raw[0..2]),
                hex(&raw[2..4]),
                hex(&raw[4..6]),
                hex(&raw[6..8]),
            ) {
                (Some(r), Some(g), Some(b), Some(a)) => Rgba::new(r, g, b, a),
                _ => fallback,
            },
            _ => fallback,
        }
    }

    #[inline]
    pub fn color(self) -> tiny_skia::Color {
        tiny_skia::Color::from_rgba8(self.r, self.g, self.b, self.a)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct CanvasCfg {
    /// 分区之间留缝（像素）
    pub gap: f64,
    /// 相邻分区向外扩这么多像素（1 = 相邻窗口重叠 1px，视觉上无缝）
    pub overlap_px: f64,
    /// 未命中填充不透明度 0..1
    pub opacity: f64,
    /// 命中填充不透明度 0..1
    pub active_opacity: f64,
    /// 未命中填充色
    pub fill_color: String,
    /// 命中填充色
    pub active_fill_color: String,
    /// 面积占比超过它就算「兜底分区」（full 这类）
    pub huge_zone_ratio: f64,
    /// 兜底分区只在鼠标进入「中心半径 × 屏幕短边」内才被选中
    pub huge_zone_center_radius: f64,
    /// 圆角（0 = 直角）
    pub radius: f64,
    pub border_width: f64,
    pub border_color: String,
    pub active_border_width: f64,
    pub active_border_color: String,
    pub shadow: ShadowCfg,
}

impl Default for CanvasCfg {
    fn default() -> Self {
        Self {
            gap: 0.0,
            overlap_px: 1.0,
            opacity: 0.08,
            active_opacity: 0.14,
            fill_color: "#3B82F6".into(),
            active_fill_color: "#22C55E".into(),
            huge_zone_ratio: 0.9,
            huge_zone_center_radius: 0.52,
            radius: 0.0,
            border_width: 1.0,
            border_color: "#FFFFFFB4".into(),
            active_border_width: 2.0,
            active_border_color: "#22C55E".into(),
            shadow: ShadowCfg::default(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct ShadowCfg {
    pub enabled: bool,
    pub color: String,
    pub blur: f64,
    pub offset_x: f64,
    pub offset_y: f64,
}

impl Default for ShadowCfg {
    fn default() -> Self {
        Self {
            enabled: false,
            color: "#00000066".into(),
            blur: 8.0,
            offset_x: 0.0,
            offset_y: 2.0,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct BadgeCfg {
    /// 徽章直径（像素），按显示器缩放系数自动放大
    pub size: f64,
    pub font_path: String,
    pub font_size: f64,
    pub active_font_size: f64,
    pub background: String,
    pub active_background: String,
    pub text_color: String,
    pub show: bool,
}

impl Default for BadgeCfg {
    fn default() -> Self {
        Self {
            size: 60.0,
            font_path: "C:/Windows/Fonts/JetBrainsMono-Bold.ttf".into(),
            font_size: 36.0,
            active_font_size: 38.0,
            background: "#3B82F6".into(),
            active_background: "#22C55E".into(),
            text_color: "#FFFFFF".into(),
            show: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct TriggerCfg {
    /// alt | ctrl | shift | right_click | chord（鼠标双键双击） | none
    pub key: String,
    /// 同时接受按住鼠标右键（与 key 是"或"）
    pub right_click_too: bool,
    /// 鼠标双键双击（左右键各按两下）的时间窗（毫秒）
    pub chord_gap_ms: u64,
    /// 双键双击触发后画布保持待命（期间拖窗口松手吸附）的时长（毫秒）
    pub chord_armed_ms: u64,
}

impl Default for TriggerCfg {
    fn default() -> Self {
        Self {
            key: "chord".into(),
            right_click_too: false,
            chord_gap_ms: 550,
            chord_armed_ms: 8000,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    Alt,
    Ctrl,
    Shift,
    RightClick,
    /// 鼠标双键双击（左右键各按两下）→ 画布待命 → 拖窗口松手吸附
    Chord,
    None,
}

impl TriggerCfg {
    pub fn trigger(&self) -> Trigger {
        match self.key.to_ascii_lowercase().as_str() {
            "alt" => Trigger::Alt,
            "ctrl" | "control" => Trigger::Ctrl,
            "shift" => Trigger::Shift,
            "right_click" | "right" | "rbutton" | "mouse_right" => Trigger::RightClick,
            "chord" | "chord2" | "double_chord" | "both_click" => Trigger::Chord,
            _ => Trigger::None,
        }
    }

    pub fn vk(&self) -> Option<u32> {
        match self.trigger() {
            Trigger::Alt => Some(0x12),
            Trigger::Ctrl => Some(0x11),
            Trigger::Shift => Some(0x10),
            _ => None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct HotkeyCfg {
    pub enabled: bool,
    /// Win+左右 在 zone 间横向循环
    pub horizontal: bool,
    /// Win+上下 在 zone 间纵向循环；关掉则让系统处理（最大化/还原）
    pub vertical: bool,
}

impl Default for HotkeyCfg {
    fn default() -> Self {
        Self {
            enabled: true,
            horizontal: true,
            vertical: false,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct BehaviorCfg {
    /// 拖动多少像素才算开始拖
    pub drag_threshold: i32,
    /// 命中变化后合并刷新的最小间隔（毫秒）
    pub redraw_debounce_ms: u64,
    /// 排除的进程名（小写，带 .exe）
    pub exclude_procs: Vec<String>,
    /// 目标窗口全屏时整段不接管
    pub disable_when_fullscreen: bool,
    /// 目标窗口最大化时不接管（拖动最大化窗口是还原语义）
    pub disable_when_maximized: bool,
    /// 是否把 WS_EX_TOOLWINDOW 的窗口也排除（企业微信等自定义主窗可能被误杀，默认 false）
    pub exclude_tool_windows: bool,
    /// 标签条上按左键后，移动超过多少像素才把拖拽交还浏览器做原生标签拖拽；
    /// 小于这个距离按「点击标签」处理（避免点击标签时手抖误触发拖动）
    pub tab_handover_px: i32,
}

impl Default for BehaviorCfg {
    fn default() -> Self {
        Self {
            drag_threshold: 3,
            redraw_debounce_ms: 60,
            exclude_procs: vec![
                "mstsc.exe".into(),
                "vmware.exe".into(),
                "cs2.exe".into(),
                "dota2.exe".into(),
            ],
            disable_when_fullscreen: true,
            disable_when_maximized: false,
            exclude_tool_windows: false,
            tab_handover_px: 10,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ZoneCfg {
    #[serde(default)]
    pub name: String,
    /// 全部为相对比例 0..1（按显示器工作区换算）
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct RendererCfg {
    /// cpu = tiny-skia（默认，已验证 <4ms 切换）；gpu = Direct2D/wgpu（需 --features gpu 编译）
    pub backend: String,
}

impl Default for RendererCfg {
    fn default() -> Self {
        Self { backend: "cpu".into() }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct UpdateCfg {
    /// GitHub 发布新版本后自动下载并升级（默认开启）
    pub enabled: bool,
    /// 检查更新的间隔（小时）
    pub check_interval_hours: u32,
}

impl Default for UpdateCfg {
    fn default() -> Self {
        Self { enabled: true, check_interval_hours: 6 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Config {
    pub canvas: CanvasCfg,
    pub badge: BadgeCfg,
    pub trigger: TriggerCfg,
    pub hotkeys: HotkeyCfg,
    pub behavior: BehaviorCfg,
    pub renderer: RendererCfg,
    pub update: UpdateCfg,
    pub zones: Vec<ZoneCfg>,
    /// 每显示器独立布局：键 = 设备名（"DISPLAY1" / 完整 "\\.\DISPLAY1"）或 "default"
    pub monitor_layouts: BTreeMap<String, Vec<ZoneCfg>>,
}

impl Config {
    /// 解析某台显示器应使用的分区布局：精确设备名 → 设备名后缀 → "default" → 全局 zones
    pub fn zones_for(&self, device: &str) -> &[ZoneCfg] {
        if let Some(v) = self.monitor_layouts.get(device) {
            return v;
        }
        let suffix = device.rsplit('\\').next().unwrap_or(device);
        if let Some(v) = self.monitor_layouts.get(suffix) {
            return v;
        }
        if let Some(v) = self.monitor_layouts.get("default") {
            return v;
        }
        &self.zones
    }

    /// 写回 TOML（原子写 + 旧文件备份为 config.toml.bak）
    pub fn save(&self, path: &std::path::Path) -> Result<(), String> {
        let text = toml::to_string_pretty(self).map_err(|e| format!("序列化失败: {e}"))?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {e}"))?;
        }
        if path.exists() {
            let _ = std::fs::copy(path, path.with_extension("toml.bak"));
        }
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text).map_err(|e| format!("写入失败: {e}"))?;
        std::fs::rename(&tmp, path).map_err(|e| format!("替换失败: {e}"))?;
        Ok(())
    }

    /// 出厂默认配置（与内置 config.toml 一致）
    pub fn builtin_default() -> Self {
        let mut cfg = toml::from_str::<Config>(crate::DEFAULT_CONFIG_TOML).unwrap_or_default();
        if cfg.zones.is_empty() {
            cfg.zones = default_zones();
        }
        sanitize(&mut cfg);
        cfg
    }

    pub fn load(path: &std::path::Path) -> Self {
        let mut cfg = match std::fs::read_to_string(path) {
            Ok(text) => toml::from_str::<Config>(&text).unwrap_or_else(|err| {
                eprintln!("[zonekit] config parse error: {err}; using defaults");
                Config::default()
            }),
            Err(_) => Config::default(),
        };
        if cfg.zones.is_empty() {
            cfg.zones = default_zones();
        }
        sanitize(&mut cfg);
        cfg
    }
}

fn default_zones() -> Vec<ZoneCfg> {
    vec![
        ZoneCfg { name: "left".into(), x: 0.0, y: 0.0, w: 0.5, h: 1.0 },
        ZoneCfg { name: "right".into(), x: 0.5, y: 0.0, w: 0.5, h: 1.0 },
        ZoneCfg { name: "left-1/3".into(), x: 0.0, y: 0.0, w: 1.0 / 3.0, h: 1.0 },
        ZoneCfg { name: "right-2/3".into(), x: 1.0 / 3.0, y: 0.0, w: 2.0 / 3.0, h: 1.0 },
    ]
}

fn clamp_zones(list: &mut [ZoneCfg]) {
    let clamp01 = |v: f64| v.clamp(0.0, 1.0);
    for z in list {
        z.x = clamp01(z.x);
        z.y = clamp01(z.y);
        z.w = clamp01(z.w).max(0.02);
        z.h = clamp01(z.h).max(0.02);
        if z.x + z.w > 1.0 {
            z.w = 1.0 - z.x;
        }
        if z.y + z.h > 1.0 {
            z.h = 1.0 - z.y;
        }
    }
}

pub fn sanitize(cfg: &mut Config) {
    clamp_zones(&mut cfg.zones);
    for list in cfg.monitor_layouts.values_mut() {
        clamp_zones(list);
    }
    cfg.canvas.opacity = cfg.canvas.opacity.clamp(0.0, 1.0);
    cfg.canvas.active_opacity = cfg.canvas.active_opacity.clamp(0.0, 1.0);
    cfg.badge.size = cfg.badge.size.clamp(16.0, 200.0);
    cfg.badge.font_size = cfg.badge.font_size.clamp(6.0, 80.0);
    cfg.badge.active_font_size = cfg.badge.active_font_size.clamp(6.0, 90.0);
    cfg.behavior.redraw_debounce_ms = cfg.behavior.redraw_debounce_ms.min(500);
    cfg.behavior.drag_threshold = cfg.behavior.drag_threshold.clamp(1, 64);
    cfg.behavior.tab_handover_px = cfg.behavior.tab_handover_px.clamp(2, 64);
    cfg.update.check_interval_hours = cfg.update.check_interval_hours.clamp(1, 168);
    cfg.trigger.chord_gap_ms = cfg.trigger.chord_gap_ms.clamp(200, 2000);
    cfg.trigger.chord_armed_ms = cfg.trigger.chord_armed_ms.clamp(1000, 60000);
    if cfg.trigger.trigger() == Trigger::Chord {
        // 双键双击模式下不再抢占右键（避免和截图/鼠标手势软件冲突）
        cfg.trigger.right_click_too = false;
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_default_enabled() {
        let cfg = Config::default();
        assert!(cfg.update.enabled);
        assert_eq!(cfg.update.check_interval_hours, 6);
    }

    #[test]
    fn json_roundtrip_preserves_config() {
        let cfg = Config::builtin_default();
        let json = serde_json::to_string(&cfg).unwrap();
        let back: Config = serde_json::from_str(&json).unwrap();
        assert_eq!(back.zones.len(), cfg.zones.len());
        assert_eq!(back.trigger.key, cfg.trigger.key);
        assert_eq!(back.renderer.backend, cfg.renderer.backend);
        assert!((back.canvas.opacity - cfg.canvas.opacity).abs() < 1e-9);
        let toml_text = toml::to_string_pretty(&back).unwrap();
        let reparsed: Config = toml::from_str(&toml_text).unwrap();
        assert_eq!(reparsed.zones.len(), cfg.zones.len());
    }

    #[test]
    fn monitor_layouts_lookup() {
        let mut cfg = Config::default();
        cfg.zones = vec![ZoneCfg { name: "a".into(), x: 0.0, y: 0.0, w: 0.5, h: 1.0 }];
        cfg.monitor_layouts.insert(
            "DISPLAY1".into(),
            vec![ZoneCfg { name: "b".into(), x: 0.0, y: 0.0, w: 1.0, h: 0.5 }],
        );
        assert_eq!(cfg.zones_for("\\\\.\\DISPLAY1")[0].name, "b");
        assert_eq!(cfg.zones_for("DISPLAY1")[0].name, "b");
        assert_eq!(cfg.zones_for("DISPLAY2")[0].name, "a");
    }

    #[test]
    fn rgba_parse_variants() {
        assert_eq!(Rgba::parse("#abc", Rgba::new(0, 0, 0, 0)), Rgba::new(0xaa, 0xbb, 0xcc, 255));
        assert_eq!(Rgba::parse("#11223344", Rgba::new(0, 0, 0, 0)), Rgba::new(0x11, 0x22, 0x33, 0x44));
        assert_eq!(Rgba::parse("nope", Rgba::new(1, 2, 3, 4)), Rgba::new(1, 2, 3, 4));
    }

    #[test]
    fn sanitize_clamps_values_and_breaks_overflow() {
        let mut cfg: Config = toml::from_str(
            r#"
[canvas]
opacity = 5.0
active_opacity = -2.0
[[zones]]
name = "x"
x = 0.8
y = 0.0
w = 0.9
h = 1.0
"#,
        )
        .unwrap();
        sanitize(&mut cfg);
        assert!(cfg.canvas.opacity <= 1.0 && cfg.canvas.opacity >= 0.0);
        assert!(cfg.canvas.active_opacity >= 0.0);
        assert!((cfg.zones[0].x + cfg.zones[0].w - 1.0).abs() < 1e-9);
    }

    #[test]
    fn trigger_parse() {
        let t = |k: &str| TriggerCfg { key: k.into(), right_click_too: false, ..TriggerCfg::default() }.trigger();
        assert_eq!(t("alt"), Trigger::Alt);
        assert_eq!(t("ctrl"), Trigger::Ctrl);
        assert_eq!(t("shift"), Trigger::Shift);
        assert_eq!(t("right_click"), Trigger::RightClick);
        assert_eq!(t("chord"), Trigger::Chord);
        assert_eq!(t("bogus"), Trigger::None);
    }
}
