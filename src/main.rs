#![windows_subsystem = "windows"]

//! zonekit —— 自由画布窗口分区（Alt+拖动吸附 + Win+方向键），Rust 版。
//!
//! 设计目标：常驻内存小、命中切换 <4ms、不阻塞输入钩子。

mod canvas;
#[cfg(feature = "gpu")]
mod gpu;
mod settings;
mod config;
mod snap;
mod win;
mod zones;
mod update;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use canvas::Canvas;
use config::{Config, Trigger};
use zones::{Monitor, Rect};

const TIMER_ID: usize = 1;
const TICK_MS: u32 = 16;

// ---- 钩子 → 主循环的极轻状态 ----
static MOUSE_PACK: AtomicI64 = AtomicI64::new(0);
static MOUSE_DOWN: AtomicBool = AtomicBool::new(false);
static RMOUSE_DOWN: AtomicBool = AtomicBool::new(false);

/// 右键当前是否按下：低级钩子状态 + 物理键异步状态（GetAsyncKeyState）双保险。
/// RDP 场景拖动中实测可能出现钩子收不到右键按下的情况；异步键状态与 Alt 触发同源，更可靠。
#[inline]
fn rmb_state() -> bool {
    RMOUSE_DOWN.load(Ordering::Relaxed)
        || unsafe { (win::GetAsyncKeyState(win::VK_RBUTTON) as u16 & 0x8000) != 0 }
}

fn pack(x: i32, y: i32) -> i64 {
    ((x as i64) << 32) | (y as u32 as i64)
}

fn unpack(v: i64) -> (i32, i32) {
    ((v >> 32) as i32, v as u32 as i32)
}

/// 键盘钩子用的最小快照（避免和主循环抢画布锁）。
struct HotkeyCtx {
    zones: Vec<Rect>,
    work: Rect,
    enabled: bool,
    horizontal: bool,
    vertical: bool,
}

static HOTKEY: OnceLock<Mutex<HotkeyCtx>> = OnceLock::new();

fn hotkey_ctx() -> &'static Mutex<HotkeyCtx> {
    HOTKEY.get_or_init(|| {
        Mutex::new(HotkeyCtx {
            zones: Vec::new(),
            work: Rect { l: 0, t: 0, r: 0, b: 0 },
            enabled: true,
            horizontal: true,
            vertical: false,
        })
    })
}

struct App {
    cfg: Config,
    canvas: Option<Canvas>,
    monitors: Vec<Monitor>,
    work: Option<Rect>,
    cur_dev: Option<String>,
    zones: Vec<Rect>,
    self_pid: u32,
    pressed: bool,
    dragging: bool,
    hwnd: win::HWND,
    rect0: Option<Rect>,
    armed_at: Option<Instant>,
    last_trigger_seen: Option<Instant>,
    /// 拖动中触发键的上一次状态（用于检测按下边沿：按一次开画布，再按一次关画布）
    trig_prev: bool,
    /// 本次拖动中已被触发键关掉画布（关闭状态下不吸附）
    trig_disarmed: bool,
    /// 全局触发键上一次状态（用于右键关闭「预览」状态的画布）
    trig_prev_any: bool,
    /// 拖动中右键的上一次状态（右键按下边沿：二次右键关闭画布）
    rmb_prev: bool,
    hit: Option<usize>,
    trigger: Trigger,
    pause_until: Option<Instant>,
    preview_until: Option<Instant>,
    last_beat: Instant,
    reload_at: Option<Instant>,
    session_probe: Instant,
    mon_probe: Instant,
    mon_sig: u64,
    inactive_hits: u32,
}

static APP: OnceLock<Mutex<App>> = OnceLock::new();

/// 钩子线程需要的配置快照（避免在钩子里锁 APP）
struct HookCfg {
    trigger_vk: Option<u32>,
    right_ok: bool,
    exclude_procs: Vec<String>,
    exclude_maximized: bool,
    exclude_tool_windows: bool,
    drag_threshold: i32,
    tab_handover_px: i32,
    top_band_px: i32,
    /// 只要配置了触发键（含 right_click_too），标签条上的左键拖动就由我们接管成窗口拖动
    intercept_tabs: bool,
}

static HOOK_CFG: OnceLock<std::sync::RwLock<HookCfg>> = OnceLock::new();

fn hook_cfg() -> &'static std::sync::RwLock<HookCfg> {
    HOOK_CFG.get_or_init(|| {
        std::sync::RwLock::new(HookCfg {
            trigger_vk: None,
            right_ok: false,
            exclude_procs: Vec::new(),
            exclude_maximized: false,
            exclude_tool_windows: false,
            drag_threshold: 3,
            tab_handover_px: 10,
            top_band_px: 42,
            intercept_tabs: false,
        })
    })
}

fn update_hook_cfg(cfg: &Config) {
    if let Ok(mut hc) = hook_cfg().write() {
        hc.trigger_vk = cfg.trigger.vk();
        hc.right_ok = cfg.trigger.trigger() == Trigger::RightClick || cfg.trigger.right_click_too;
        hc.exclude_procs = cfg.behavior.exclude_procs.clone();
        hc.exclude_maximized = cfg.behavior.disable_when_maximized;
        hc.exclude_tool_windows = cfg.behavior.exclude_tool_windows;
        hc.drag_threshold = cfg.behavior.drag_threshold;
        hc.tab_handover_px = cfg.behavior.tab_handover_px;
        hc.top_band_px = cfg.behavior.top_band_px;
        hc.intercept_tabs = cfg.trigger.vk().is_some() || cfg.trigger.right_click_too;
    }
}
/// 自定义拖动（浏览器标签/自绘标题栏）：钩子线程直接移动窗口，不依赖应用自己的拖动逻辑
static CUSTOM_DRAG: AtomicBool = AtomicBool::new(false);
static DRAG_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
static DRAG_OFF: AtomicI64 = AtomicI64::new(0);
static DRAG_START: AtomicI64 = AtomicI64::new(0);
static DRAG_MOVED: AtomicBool = AtomicBool::new(false);
static ALLOW_INJECTED: AtomicBool = AtomicBool::new(false);
static SYNTHESIZING: AtomicBool = AtomicBool::new(false);
/// 合成点击后的一小段时间内忽略注入事件（防止被再次转换成拖动）
static SYNTH_UNTIL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// 待补发的点击：0=无 1=待按下 2=待抬起
static SYNTH_PENDING: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
/// 右键触发拖动：按下右键时记录起点与目标窗口，移动过阈值后在标题栏/标签条开始自定义拖动
static RMB_START: AtomicI64 = AtomicI64::new(0);
static RMB_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
static RMB_DRAGGING: AtomicBool = AtomicBool::new(false);
/// 右键按下时是否落在可拖动区域（标题栏/标签条）：是则在按下时吞掉、抬起时补发右键点击
static RMB_CANDIDATE: AtomicBool = AtomicBool::new(false);
/// 右键按下已被当成拖动触发键吞掉：配套的右键抬起也要吞掉，否则 DefWindowProc 会由
/// WM_RBUTTONUP 合成 WM_CONTEXTMENU，松手后浏览器弹出页面右键菜单
static SWALLOW_RUP: AtomicBool = AtomicBool::new(false);
/// 左键按下落在浏览器标签条时记录（用于「左键拖标签 + 中途右键触发」接管）
static LDOWN_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
static LDOWN_POS: AtomicI64 = AtomicI64::new(0);
static LDOWN_TAB: AtomicBool = AtomicBool::new(false);
/// 本次左键按下的起点是否在可拖动区域（标题栏/标签条），用于只在这些场景下吞右键
static LDOWN_IN_REGION: AtomicBool = AtomicBool::new(false);
/// 标签条上的左键按下已交还给浏览器（Chrome 正在做原生标签拖拽；之后再按触发键可接管回来）
static HANDED: AtomicBool = AtomicBool::new(false);
/// tick 里补发一个左键按下，把标签拖拽交还给浏览器
static HANDOVER_REQ: AtomicBool = AtomicBool::new(false);
/// 交还前的原始窗口句柄（接管时用）
static HAND_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
/// 最近一次自定义拖动的目标窗口（松手吸附用：撕出标签后目标可能是新窗口，不再是 App 最初按下的旧窗口）
static DRAG_LAST_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
/// 最近一次自定义拖动是否真的移动过（true 才在松手时吸附；纯点击不算拖动）
static LAST_DRAG_MOVED: AtomicBool = AtomicBool::new(false);
/// 接管时给 App 补记触发时间（右键按得很快 / tick 没采到时也不会丢掉吸附资格）
static TAKEOVER_ARMED: AtomicBool = AtomicBool::new(false);
/// 浏览器标签已撕出成独立新窗口：接管后的拖动/吸附目标改成的这个新窗口（0 = 未撕出）
static HAND_DETACHED: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
/// 合成点击的类型：1=左键 2=右键
static SYNTH_KIND: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(1);
static SYNTH_AT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

static LAST_TRIG: AtomicBool = AtomicBool::new(false);
static VERBOSE: AtomicBool = AtomicBool::new(false);

pub fn verbose() -> bool {
    VERBOSE.load(Ordering::Relaxed)
}

#[repr(C)]
pub struct ExceptionRecord {
    pub code: u32,
    pub flags: u32,
    pub record: *mut core::ffi::c_void,
    pub address: *mut core::ffi::c_void,
    pub num_params: u32,
    pub info: [usize; 15],
}

#[repr(C)]
pub struct ExceptionPointers {
    pub record: *mut ExceptionRecord,
    pub context: *mut core::ffi::c_void,
}

#[link(name = "kernel32")]
extern "system" {
    fn SetUnhandledExceptionFilter(
        filter: Option<unsafe extern "system" fn(*mut ExceptionPointers) -> i32>,
    ) -> isize;
}

#[repr(C)]
struct MiniDumpExceptionInfo {
    thread_id: u32,
    exception_pointers: *mut ExceptionPointers,
    client_pointers: i32,
}

/// 崩溃时写 minidump 到 %LOCALAPPDATA%\zonekit\crash-<unix_ts>.dmp（dbghelp 动态加载）
fn write_crash_dump(p: *mut ExceptionPointers) {
    type Fn = unsafe extern "system" fn(
        isize,
        u32,
        isize,
        u32,
        *mut MiniDumpExceptionInfo,
        *mut core::ffi::c_void,
        *mut core::ffi::c_void,
    ) -> i32;
    use std::sync::OnceLock;
    static FN: OnceLock<usize> = OnceLock::new();
    let addr = *FN.get_or_init(|| win::proc_addr("dbghelp.dll", "MiniDumpWriteDump") as usize);
    if addr == 0 {
        logln("[fatal] dbghelp unavailable, no minidump");
        return;
    }
    let f: Fn = unsafe { std::mem::transmute(addr) };
    let dir = std::env::var("LOCALAPPDATA")
        .map(|d| std::path::Path::new(&d).join("zonekit"))
        .unwrap_or_else(|_| std::path::PathBuf::from("."));
    let _ = std::fs::create_dir_all(&dir);
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let path = dir.join(format!("crash-{ts}.dmp"));
    let wpath = win::wide(&path.to_string_lossy());
    let hfile = unsafe {
        win::CreateFileW(wpath.as_ptr(), 0x4000_0000, 0, std::ptr::null(), 2, 0x80, 0)
    };
    if hfile == 0 || hfile == -1isize {
        logln("[fatal] could not create minidump file");
        return;
    }
    let mut info = MiniDumpExceptionInfo {
        thread_id: unsafe { win::GetCurrentThreadId() },
        exception_pointers: p,
        client_pointers: 0,
    };
    let ok = unsafe {
        f(
            -1isize,
            std::process::id(),
            hfile,
            0,
            &mut info,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    unsafe { win::CloseHandle(hfile); }
    logln(&format!("[fatal] minidump {} ok={}", path.display(), ok));
}

unsafe extern "system" fn crash_filter(p: *mut ExceptionPointers) -> i32 {
    if !p.is_null() && !(*p).record.is_null() {
        let rec = (*p).record;
        logln(&format!(
            "[fatal] unhandled exception code={:#010x} addr={:p}",
            (*rec).code, (*rec).address
        ));
    } else {
        logln("[fatal] unhandled exception (no record)");
    }
    write_crash_dump(p);
    1 // EXCEPTION_EXECUTE_HANDLER
}

fn getattr_trigger(_a: &App) -> bool {
    LAST_TRIG.load(Ordering::Relaxed)
}

fn set_trigger_seen(_a: &mut App, v: bool) {
    LAST_TRIG.store(v, Ordering::Relaxed);
}

fn app() -> &'static Mutex<App> {
    APP.get()
        .expect("app not initialized")
}

/// 鼠标绝对移动到 (x, y)（虚拟桌面坐标，支持负坐标的多显示器布局）。
/// 走 mouse_event 的注入 MOVE 事件：会正常进入输入队列、经过钩子并送到浏览器。
unsafe fn mouse_move_abs(x: i32, y: i32) {
    let vx = win::GetSystemMetrics(win::SM_XVIRTUALSCREEN);
    let vy = win::GetSystemMetrics(win::SM_YVIRTUALSCREEN);
    let vw = win::GetSystemMetrics(win::SM_CXVIRTUALSCREEN).max(2);
    let vh = win::GetSystemMetrics(win::SM_CYVIRTUALSCREEN).max(2);
    let nx = ((x - vx) as i64 * 65535 / (vw as i64 - 1)).clamp(0, 65535) as u32;
    let ny = ((y - vy) as i64 * 65535 / (vh as i64 - 1)).clamp(0, 65535) as u32;
    win::mouse_event(
        win::MOUSEEVENTF_MOVE | win::MOUSEEVENTF_ABSOLUTE | win::MOUSEEVENTF_VIRTUALDESK,
        nx,
        ny,
        0,
        0,
    );
}

/// 分两拍补发一次点击（down → 约 40ms → up）
fn pump_synth_click() {
    if HANDOVER_REQ.swap(false, Ordering::Relaxed) {
        // 没有触发键、用户在标签条上开始拖动：补一个左键按下，把标签拖拽交还给浏览器。
        // 必须在**最开始按下的标签位置**补发：用户拖得快时，当前光标可能已经离开标签条甚至
        // 离开窗口，按当前位置补发浏览器不会把它当标签拖拽，表现就是“标签很难拖动”。
        // 所以：先把光标移回原按下点补 LEFTDOWN，再立刻移回用户当前光标位置（Edge 已收到
        // 按下并捕获鼠标，随后的 MOVE 会让它从原标签开始原生拖拽）。
        let now = unsafe { win::GetTickCount64() };
        SYNTH_UNTIL.store(now + 1500, Ordering::Relaxed);
        // MOUSE_DOWN 由本进程的钩子维护（LDOWN 置 true、LUP 置 false），对物理输入和
        // 注入输入都一致；不要用 GetAsyncKeyState(VK_LBUTTON)（注入的 mouse_event 在
        // 另一进程里未必反映为按下，会让自动化测试/远程工具里的交接全部被跳过）。
        if !HANDED.load(Ordering::Relaxed) || !MOUSE_DOWN.load(Ordering::Relaxed) {
            // 按下→移动→松手全落在同一个 tick（<16ms 甩手），或期间触发键已经接管：
            // 拖拽已经结束/已经由别人处理，不能再补发 LEFTDOWN，否则浏览器会停在
            // “左键按下未松开”的拖拽状态直到下一次点击。
            logln("[drag] handover skipped (drag already ended or taken over)");
        } else {
            let packed = LDOWN_POS.load(Ordering::Relaxed);
            let (cx, cy) = unpack(MOUSE_PACK.load(Ordering::Relaxed));
            unsafe {
                if packed != 0 {
                    let (px, py) = unpack(packed);
                    mouse_move_abs(px, py);
                    win::mouse_event(win::MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0);
                    if px != cx || py != cy {
                        mouse_move_abs(cx, cy);
                    }
                } else {
                    win::mouse_event(win::MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0);
                }
            }
            logln("[drag] tab press handed to browser (native tab drag)");
        }
    }
    let st = SYNTH_PENDING.load(Ordering::Relaxed);
    if st == 0 {
        return;
    }
    let now = unsafe { win::GetTickCount64() };
    if now < SYNTH_AT.load(Ordering::Relaxed) {
        return;
    }
    let down = if SYNTH_KIND.load(Ordering::Relaxed) == 2 {
        win::MOUSEEVENTF_RIGHTDOWN
    } else {
        win::MOUSEEVENTF_LEFTDOWN
    };
    let up = if SYNTH_KIND.load(Ordering::Relaxed) == 2 {
        win::MOUSEEVENTF_RIGHTUP
    } else {
        win::MOUSEEVENTF_LEFTUP
    };
    if SYNTH_KIND.load(Ordering::Relaxed) == 1 {
        // 左键点击回放：down 与 up 必须在同一拍紧挨着发，不能中间隔 45ms。
        // 否则用户点完标签马上移动鼠标，浏览器会以为左键还按着 → 把标签页拖起来。
        unsafe {
            win::mouse_event(win::MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0);
            win::mouse_event(win::MOUSEEVENTF_LEFTUP, 0, 0, 0, 0);
        }
        SYNTH_PENDING.store(0, Ordering::Relaxed);
    } else if st == 1 {
        unsafe { win::mouse_event(down, 0, 0, 0, 0) };
        SYNTH_PENDING.store(2, Ordering::Relaxed);
        SYNTH_AT.store(now + 45, Ordering::Relaxed);
    } else {
        unsafe { win::mouse_event(up, 0, 0, 0, 0) };
        SYNTH_PENDING.store(0, Ordering::Relaxed);
    }
}

impl App {
    fn reload(&mut self) {
        self.cfg = Config::load(&config_path());
        self.trigger = self.cfg.trigger.trigger();
        if let Some(c) = self.canvas.as_mut() {
            c.invalidate();
        }
        self.refresh_layout();
        self.warm();
        logln("[app] config reloaded");
    }

    fn preview(&mut self) {
        if let (Some(work), zs) = (self.work, self.zones.clone()) {
            let cfg = self.cfg.clone();
            let scale = self.scale_hint();
            // 预览高亮面积最大的分区（通常就是 0..1 的 full 分区）：整块画布铺满屏幕可见
            let idx = zs
                .iter()
                .enumerate()
                .max_by_key(|(_, z)| z.area())
                .map(|(i, _)| i);
            let canvas = self.ensure_canvas();
            canvas.show(work, &zs, idx, &cfg, scale);
            self.preview_until = Some(Instant::now() + Duration::from_secs(3));
            logln("[app] preview canvas 3s");
        }
    }

    /// 让当前布局跟随某台显示器（物理范围或设备变了才重算 zones，并同步给键盘钩子）
    /// 分区比例 0..1 映射到显示器工作区（rcWork，不含任务栏）：0%-100% 分区贴到任务栏上沿，窗口不会被任务栏遮住。
    /// 画布铺满整个工作区。
    fn apply_monitor(&mut self, m: &Monitor) {
        if self.work == Some(m.work)
            && self.cur_dev.as_deref() == Some(m.device.as_str())
            && !self.zones.is_empty()
        {
            return;
        }
        self.work = Some(m.work);
        self.cur_dev = Some(m.device.clone());
        self.zones = zones::zones_px(
            self.cfg.zones_for(&m.device),
            m.work,
            self.cfg.canvas.gap,
            self.cfg.canvas.overlap_px,
        );
        if let Ok(mut hk) = hotkey_ctx().lock() {
            hk.zones = self.zones.clone();
            hk.work = m.work;
        }
    }

    fn refresh_layout(&mut self) {
        update_hook_cfg(&self.cfg);
        self.monitors = zones::monitors();
        if self.monitors.is_empty() {
            return;
        }
        let (mx, my) = unpack(MOUSE_PACK.load(Ordering::Relaxed));
        let mon = zones::monitor_at(&self.monitors, mx, my)
            .or_else(|| self.monitors.first())
            .cloned();
        if let Some(m) = mon {
            self.cur_dev = None; // 配置可能刚被重载，强制重算
            self.apply_monitor(&m);
            if let Ok(mut hk) = hotkey_ctx().lock() {
                hk.enabled = self.cfg.hotkeys.enabled;
                hk.horizontal = self.cfg.hotkeys.horizontal;
                hk.vertical = self.cfg.hotkeys.vertical;
            }
            if let Some(c) = self.canvas.as_mut() {
                c.invalidate();
            }
        }
    }

    fn scale_hint(&self) -> f64 {
        let (mx, my) = unpack(MOUSE_PACK.load(Ordering::Relaxed));
        zones::monitor_at(&self.monitors, mx, my)
            .map(|m| m.scale())
            .unwrap_or(1.0)
    }

    fn ensure_canvas(&mut self) -> &mut Canvas {
        if self.canvas.is_none() {
            self.canvas = Canvas::new(&self.cfg);
        }
        self.canvas.as_mut().expect("canvas")
    }

    fn warm(&mut self) {
        let (Some(work), zones) = (self.work, self.zones.clone()) else {
            return;
        };
        let cfg = self.cfg.clone();
        let scale = self.scale_hint();
        let canvas = self.ensure_canvas();
        let _ = canvas.warm(work, &zones, &cfg, scale);
    }

    fn trigger_down(&self) -> bool {
        #[inline]
        fn vk_down(vk: i32) -> bool {
            unsafe { win::GetAsyncKeyState(vk) as u16 & 0x8000 != 0 }
        }
        let by_key = match self.trigger {
            Trigger::Alt => vk_down(win::VK_MENU),
            Trigger::Ctrl => vk_down(win::VK_CONTROL),
            Trigger::Shift => vk_down(win::VK_SHIFT),
            Trigger::RightClick => rmb_state(),
            Trigger::None => false,
        };
        by_key
            || (self.cfg.trigger.right_click_too && self.trigger != Trigger::RightClick
                && rmb_state())
    }

    fn tick(&mut self) {
        pump_synth_click();
        if settings::RELOAD_REQ.swap(false, Ordering::Relaxed) {
            self.reload();
        }
        if settings::PREVIEW_REQ.swap(false, Ordering::Relaxed) {
            self.preview();
        }
        if self.last_beat.elapsed().as_secs() >= 30 {
            self.last_beat = Instant::now();
            logln(&format!(
                "[beat] alive zones={} pressed={} dragging={}",
                self.zones.len(), self.pressed, self.dragging
            ));
        }
        static FIRST: AtomicBool = AtomicBool::new(true);
        if FIRST.swap(false, Ordering::Relaxed) {
            logln("[app] first tick");
        }
        if let Some(until) = self.pause_until {
            if Instant::now() < until {
                return;
            }
            self.pause_until = None;
        }
        if self.mon_probe.elapsed().as_secs() >= 2 {
            self.mon_probe = Instant::now();
            let ms = zones::monitors();
            let sig = monitors_sig(&ms);
            if self.mon_sig != 0 && sig != self.mon_sig {
                logln("[app] monitor signature changed -> reload in 400ms");
                self.monitors = ms;
                self.reload_at = Some(Instant::now() + Duration::from_millis(400));
            }
            self.mon_sig = sig;
        }
        if self.session_probe.elapsed().as_secs() >= 5 {
            self.session_probe = Instant::now();
            let state = session_connect_state();
            // 0=Active 4=Disconnected(RDP 断开，**必须继续运行**，重连还是同一会话)
            // 5=Idle 8=Down 才是会话真的要没了
            if state == 5 || state == 8 {
                self.inactive_hits += 1;
                if self.inactive_hits >= 3 {
                    logln(&format!(
                        "[zonekit] session gone (state={state}) -> exit"
                    ));
                    unsafe { win::PostQuitMessage(0) };
                }
            } else {
                if state == 4 && self.inactive_hits == 0 {
                    self.inactive_hits = 0;
                    logln("[zonekit] session disconnected (RDP 断开)，继续常驻");
                }
                self.inactive_hits = 0;
            }
        }
        if let Some(at) = self.reload_at {
            if Instant::now() >= at {
                self.reload_at = None;
                if let Some(c) = self.canvas.as_mut() {
                    c.invalidate();
                }
                self.refresh_layout();
                self.warm();
                logln("[app] layout reloaded after display change");
            }
        }
        if let Some(t) = self.preview_until {
            if Instant::now() >= t {
                if let Some(c) = self.canvas.as_mut() {
                    c.hide();
                }
                self.preview_until = None;
            }
        }
        let down = MOUSE_DOWN.load(Ordering::Relaxed);
        let (mx, my) = unpack(MOUSE_PACK.load(Ordering::Relaxed));

        let trig = self.trigger_down();
        if TAKEOVER_ARMED.swap(false, Ordering::Relaxed) {
            self.last_trigger_seen = Some(Instant::now());
        }
        if trig != getattr_trigger(self) {
            if VERBOSE.load(Ordering::Relaxed) {
                logln(&format!("[app] trigger {} (vk={:?})", trig, self.trigger));
            }
            set_trigger_seen(self, trig);
        }
        // 右键 / 触发键再次按下：关闭「预览」状态（托盘/设置页预览 3 秒）的画布
        if trig && !self.trig_prev_any && self.preview_until.is_some() {
            if let Some(c) = self.canvas.as_mut() {
                c.hide();
            }
            self.preview_until = None;
            logln("[app] preview canvas closed by trigger");
        }
        self.trig_prev_any = trig;
        if trig && !self.trig_disarmed {
            self.last_trigger_seen = Some(Instant::now());
        }
        // 兜底：浏览器标签拖拽已交还（HANDED）时按下触发键（右键/Alt…）。
        // - 标签还在原窗口里拖：Esc 取消浏览器拖拽，接管成自定义窗口拖动；
        // - 标签已撕出成独立新窗口：绝不能 Esc（会把标签收回原窗口 = 浏览器“恢复”），
        //   也不抢成自定义拖动（会和浏览器原生拖拽打架）；让浏览器继续拖着新窗口，
        //   ZoneKit 只负责画布与松手吸附（App 的目标窗口切到新窗口）。
        if HANDED.load(Ordering::Relaxed) && trig {
            let det = unsafe { handed_detached_target(mx, my) };
            if det != 0 {
                HAND_DETACHED.store(det, Ordering::Relaxed);
                TAKEOVER_ARMED.store(true, Ordering::Relaxed);
                if self.pressed {
                    self.hwnd = det;
                }
            } else {
                unsafe {
                    takeover_from_handed(mx, my);
                }
            }
        }
        // 浏览器标签撕出成新窗口后，接管目标是那个新窗口：App 的拖动/吸附目标必须跟着换，
        // 否则松手时仍会去吸附旧窗口（新窗口留在原地）。
        if CUSTOM_DRAG.load(Ordering::Relaxed) {
            let dh = DRAG_HWND.load(Ordering::Relaxed);
            if dh != 0 && dh != self.hwnd && self.pressed {
                self.hwnd = dh;
            }
        }

        if down && !self.pressed {
            self.on_down(mx, my);
        } else if down && self.pressed {
            self.on_move(mx, my);
        } else if !down && self.pressed {
            self.on_up(mx, my);
        }
    }

    fn on_down(&mut self, x: i32, y: i32) {
        HAND_DETACHED.store(0, Ordering::Relaxed);
        if !CUSTOM_DRAG.load(Ordering::Relaxed) {
            DRAG_LAST_HWND.store(0, Ordering::Relaxed);
            LAST_DRAG_MOVED.store(false, Ordering::Relaxed);
        }
        let _ = &x;
        let cand = snap::is_candidate(
            snap::root_from_point(x, y),
            self.self_pid,
            &self.cfg.behavior.exclude_procs,
            self.cfg.behavior.disable_when_maximized,
            self.cfg.behavior.exclude_tool_windows,
        );
        if !cand {
            let h = snap::root_from_point(x, y);
            logln(&format!(
                "[miss] down ({x},{y}) 窗口被排除 hwnd={h:#x} class={} proc={}",
                snap::class_name(h),
                snap::proc_name(h)
            ));
        } else if VERBOSE.load(Ordering::Relaxed) {
            let h = snap::root_from_point(x, y);
            logln(&format!("[app] down ({x},{y}) hwnd={h:#x} cand=true"));
        }
        self.pressed = true;
        self.dragging = false;
        self.hit = None;
        self.armed_at = None;
        self.trig_prev = false;
        self.trig_disarmed = false;
        self.rmb_prev = false;
        self.hwnd = snap::root_from_point(x, y);
        self.rect0 = snap::window_rect(self.hwnd);
        if !snap::is_candidate(
            self.hwnd,
            self.self_pid,
            &self.cfg.behavior.exclude_procs,
            self.cfg.behavior.disable_when_maximized,
            self.cfg.behavior.exclude_tool_windows,
        ) {
            self.hwnd = 0;
            self.rect0 = None;
            return;
        }
        if self.cfg.behavior.disable_when_fullscreen {
            if let Some(r) = snap::visible_rect(self.hwnd) {
                if let Some(mon) = zones::monitor_at(&self.monitors, r.l, r.t) {
                    if zones::is_fullscreen(self.hwnd, r, mon) {
                        self.hwnd = 0;
                        self.rect0 = None;
                    }
                }
            }
        }
    }

    fn on_move(&mut self, x: i32, y: i32) {
        if self.hwnd == 0 {
            return;
        }
        let Some(rect) = snap::window_rect(self.hwnd) else { return };
        if !self.dragging && RMB_DRAGGING.load(Ordering::Relaxed) {
            // 右键拖动：自定义拖动已开始（移动过阈值），直接进入拖动态
            self.dragging = true;
            logln(&format!(
                "[drag] start (right-button) hwnd={:#x} class={} proc={}",
                self.hwnd,
                snap::class_name(self.hwnd),
                snap::proc_name(self.hwnd)
            ));
        }
        if !self.dragging {
            if let Some(r0) = self.rect0 {
                let moved = (rect.l - r0.l).abs() + (rect.t - r0.t).abs();
                if moved >= self.cfg.behavior.drag_threshold {
                    self.dragging = true;
                    logln(&format!(
                        "[drag] start hwnd={:#x} class={} proc={} rect=({},{},{},{})",
                        self.hwnd,
                        snap::class_name(self.hwnd),
                        snap::proc_name(self.hwnd),
                        rect.l, rect.t, rect.r, rect.b
                    ));
                }
            }
        }
        if !self.dragging {
            return;
        }
        // 触发键 / 右键按下边沿：第一次按下 → 武装并显示画布；
        // 再按一次（第二次右键点击 / 再次按触发键）→ 关闭画布，本次拖动不再吸附
        let rmb = rmb_state();
        let rmb_rising = rmb && !self.rmb_prev;
        self.rmb_prev = rmb;
        let trig_now = self.trigger_down();
        let trig_rising = trig_now && !self.trig_prev;
        self.trig_prev = trig_now;
        if rmb_rising || trig_rising {
            if self.armed_at.is_some() {
                self.armed_at = None;
                self.trig_disarmed = true;
                if let Some(c) = self.canvas.as_mut() {
                    c.hide();
                }
                logln("[drag] trigger pressed again -> canvas closed");
            } else {
                self.armed_at = Some(Instant::now());
                self.trig_disarmed = false;
                logln("[drag] trigger armed canvas");
            }
        }
        if self.armed_at.is_none() {
            // 从未激活：不显示（Alt 一直没按）
            if let Some(c) = self.canvas.as_mut() {
                c.hide();
            }
            return;
        }
        // 鼠标所在显示器 → zones（按物理范围缓存，避免每帧重算）
        let mon = zones::monitor_at(&self.monitors, x, y).cloned();
        let Some(mon) = mon else { return };
        self.apply_monitor(&mon);
        let zs = self.zones.clone();
        let hit = zones::pick_nearest(&zs, x, y, self.cfg.canvas.huge_zone_ratio, self.cfg.canvas.huge_zone_center_radius);
        self.hit = hit;
        let cfg = self.cfg.clone();
        let canvas = self.ensure_canvas();
        // 画布铺满工作区（rcWork，不含任务栏）
        canvas.show(mon.work, &zs, hit, &cfg, mon.scale());
    }

    fn on_up(&mut self, x: i32, y: i32) {
        let last_hwnd = DRAG_LAST_HWND.swap(0, Ordering::Relaxed);
        let last_moved = LAST_DRAG_MOVED.swap(false, Ordering::Relaxed);
        let detached = HAND_DETACHED.swap(0, Ordering::Relaxed);
        let target = if last_hwnd != 0 && last_moved {
            last_hwnd
        } else if detached != 0 {
            detached
        } else {
            self.hwnd
        };
        let was_drag = self.dragging || (last_hwnd != 0 && last_moved) || detached != 0;
        let armed = !self.trig_disarmed
            && (self.armed_at.is_some()
                || self
                    .last_trigger_seen
                    .map_or(false, |t| t.elapsed() < Duration::from_millis(1500)));
        if let Some(c) = self.canvas.as_mut() {
            c.hide();
        }
        if was_drag {
            logln(&format!(
                "[drag] end hwnd={:#x} armed={armed} target={}",
                target,
                self.hit.map(|i| i as i64).unwrap_or(-1)
            ));
            if !armed {
                logln("[miss] 拖了但没检测到触发键（Alt/右键 都没被读到）");
            }
        }
        if was_drag && armed && target != 0 {
            let mon = zones::monitor_at(&self.monitors, x, y).cloned();
            if let Some(mon) = mon {
                self.apply_monitor(&mon);
                let zs = self.zones.clone();
                if let Some(idx) = zones::pick_nearest(&zs, x, y, self.cfg.canvas.huge_zone_ratio, self.cfg.canvas.huge_zone_center_radius) {
                    logln(&format!("[drag] up ({x},{y}) -> zone {} (zones={})", idx + 1, zs.len()));
                    let ok = snap::snap_to(target, zs[idx]);
                    if ok {
                        if verbose() {
                            logln(&format!("[app] snap zone={} ok", idx + 1));
                        }
                    } else {
                        logln(&format!(
                            "[miss] 吸附失败 zone={} proc={} （窗口拒绝改变位置/尺寸）",
                            idx + 1,
                            snap::proc_name(target)
                        ));
                    }
                }
            }
        }
        self.pressed = false;
        self.dragging = false;
        self.hwnd = 0;
        self.rect0 = None;
        self.hit = None;
        self.armed_at = None;
        self.trig_prev = false;
        self.trig_disarmed = false;
        self.rmb_prev = false;
    }
}

// ---------------- 钩子 ----------------

/// 开始自定义拖动：记录光标相对窗口左上角的偏移；最大化窗口先还原并按比例映射光标。
unsafe fn begin_custom_drag(hwnd: win::HWND, x: i32, y: i32) -> bool {
    let mut rc = win::RECT { left: 0, top: 0, right: 0, bottom: 0 };
    if win::GetWindowRect(hwnd, &mut rc) == 0 {
        return false;
    }
    let (mut off_x, mut off_y) = (x - rc.left, y - rc.top);
    if win::IsZoomed(hwnd) != 0 {
        let max_w = (rc.right - rc.left).max(1);
        let max_h = (rc.bottom - rc.top).max(1);
        win::ShowWindow(hwnd, win::SW_RESTORE);
        let mut rc2 = win::RECT { left: 0, top: 0, right: 0, bottom: 0 };
        if win::GetWindowRect(hwnd, &mut rc2) != 0 {
            let rw = rc2.right - rc2.left;
            let rh = rc2.bottom - rc2.top;
            off_x = ((x - rc.left) as f64 * rw as f64 / max_w as f64) as i32;
            off_y = ((y - rc.top) as f64 * rh as f64 / max_h as f64) as i32;
            win::SetWindowPos(
                hwnd,
                0,
                x - off_x,
                y - off_y,
                0,
                0,
                win::SWP_NOZORDER | win::SWP_NOACTIVATE | win::SWP_NOSIZE,
            );
        }
    }
    win::SetForegroundWindow(hwnd);
    DRAG_HWND.store(hwnd, Ordering::Relaxed);
    DRAG_LAST_HWND.store(hwnd, Ordering::Relaxed);
    DRAG_OFF.store(pack(off_x, off_y), Ordering::Relaxed);
    DRAG_START.store(pack(x, y), Ordering::Relaxed);
    DRAG_MOVED.store(false, Ordering::Relaxed);
    CUSTOM_DRAG.store(true, Ordering::Relaxed);
    true
}

/// 右键触发：按住右键拖动窗口（标题栏 HTCAPTION / 浏览器顶部标签条 HTCLIENT）。
/// 按下时不拦截普通右键（不移动就是普通的右键菜单）；移动超过阈值且落点在标题栏/标签条，
/// 才开始自定义拖动，并吞掉后续的鼠标移动与右键抬起，之后由 App 走正常的画布/吸附流程。
/// 截图/工具浮层：Layered / Transparent / NoActivate，或「置顶 + 工具窗」。
/// 这些窗口既不能当普通窗口拖，也不能把顶部 42px 当成浏览器标签条。
unsafe fn is_overlay_window(hwnd: win::HWND) -> bool {
    if hwnd == 0 {
        return true;
    }
    let ex = win::GetWindowLongPtrW(hwnd, win::GWL_EXSTYLE);
    if ex & (win::WS_EX_LAYERED | win::WS_EX_TRANSPARENT | win::WS_EX_NOACTIVATE) != 0 {
        return true;
    }
    ex & win::WS_EX_TOOLWINDOW != 0 && ex & win::WS_EX_TOPMOST != 0
}

/// 顶部条带只有在窗口带标准标题栏时才可能是浏览器标签条。
/// 无标题栏的全屏截图选区/桌面浮层一律不接管。
unsafe fn top_band_interceptable(hwnd: win::HWND) -> bool {
    if is_overlay_window(hwnd) {
        return false;
    }
    // 远程桌面客户端（Windows App/msrdc、mstsc）的 client 区是「远端桌面画面」，
    // 不是浏览器标签条：只认它的原生 caption（HTCAPTION），不能把 client 顶部 42px×DPI 当标签条，
    // 否则会「超出范围」把远端画面顶部当成 Windows App 自己的顶部。
    let cls = snap::class_name(hwnd);
    if cls == "TscShellContainerClass" {
        return false;
    }
    let proc_name = snap::proc_name(hwnd);
    if proc_name.eq_ignore_ascii_case("msrdc.exe") || proc_name.eq_ignore_ascii_case("mstsc.exe") {
        return false;
    }
    const WS_CAPTION: isize = 0x00C0_0000;
    const WS_THICKFRAME: isize = 0x0004_0000;
    let style = win::GetWindowLongPtrW(hwnd, win::GWL_STYLE);
    // 带标准标题栏或可调边框的普通窗口（各软件自绘标题栏样式不同，不再限定必须 WS_CAPTION）
    style & (WS_CAPTION | WS_THICKFRAME) != 0
}

/// 顶部带区间 (上界, 下界)：上界取 DWM 可见顶（不含窗口矩形里的不可见边框），
/// 下界 = 上界 + behavior.top_band_px × DPI。不同软件标题栏/标签条高度不同，带高可调。
unsafe fn top_band_limits(hwnd: win::HWND, hc: &HookCfg) -> (i32, i32) {
    let top = snap::visible_rect(hwnd)
        .map(|r| r.t)
        .or_else(|| snap::window_rect(hwnd).map(|r| r.t))
        .unwrap_or(0);
    let dpi = win::GetDpiForWindow(hwnd);
    let scale = if dpi == 0 { 1.0 } else { dpi as f64 / 96.0 };
    let band = (hc.top_band_px.max(8) as f64 * scale).round() as i32;
    (top, top + band)
}

/// (x,y) 是否落在窗口顶部「浏览器标签条」上（HTCLIENT 且位于顶部条带内）
unsafe fn tab_strip_at(hwnd: win::HWND, x: i32, y: i32, hc: &HookCfg) -> bool {
    if hwnd == 0 {
        return false;
    }
    if !snap::is_candidate(
        hwnd,
        std::process::id(),
        &hc.exclude_procs,
        hc.exclude_maximized,
        hc.exclude_tool_windows,
    ) {
        return false;
    }
    if !top_band_interceptable(hwnd) {
        return false;
    }
    let (btop, bbot) = top_band_limits(hwnd, &hc);
    if y < btop || y > bbot {
        return false;
    }
    let lp = (((y as isize) & 0xFFFF) << 16) | ((x as isize) & 0xFFFF);
    let mut ht: usize = 0;
    let r = win::SendMessageTimeoutW(hwnd, win::WM_NCHITTEST, 0, lp, win::SMTO_ABORTIFHUNG, 30, &mut ht);
    r != 0 && ht == win::HTCLIENT as usize
}

/// (x,y) 是否落在窗口的「标题栏（HTCAPTION）」或「浏览器顶部标签条（HTCLIENT 顶部条带）」上
unsafe fn in_drag_region(hwnd: win::HWND, x: i32, y: i32, hc: &HookCfg) -> bool {
    if hwnd == 0 {
        return false;
    }
    if !snap::is_candidate(
        hwnd,
        std::process::id(),
        &hc.exclude_procs,
        hc.exclude_maximized,
        hc.exclude_tool_windows,
    ) {
        return false;
    }
    if is_overlay_window(hwnd) {
        return false;
    }
    let lp = (((y as isize) & 0xFFFF) << 16) | ((x as isize) & 0xFFFF);
    let mut ht: usize = 0;
    let r = win::SendMessageTimeoutW(hwnd, win::WM_NCHITTEST, 0, lp, win::SMTO_ABORTIFHUNG, 30, &mut ht);
    if r == 0 {
        return false;
    }
    if ht == win::HTCAPTION as usize {
        // 原生标题栏：Windows 命中测试已判为 caption → 直接是拖动区（不限固定带高，适配不同软件标题栏）
        return true;
    }
    if ht == win::HTCLIENT as usize && top_band_interceptable(hwnd) {
        let (btop, bbot) = top_band_limits(hwnd, &hc);
        return y >= btop && y <= bbot;
    }
    false
}

/// 当前是否按着触发键（右键或配置的键）
unsafe fn cfg_trigger_active(hc: &HookCfg) -> bool {
    (hc.right_ok && rmb_state())
        || hc.trigger_vk.map_or(false, |vk| {
            (win::GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0
        })
}

/// 没有触发键、用户在标签条上开始拖动：把左键按下交还浏览器（原生标签排序 / 撕出窗口）
unsafe fn handover_to_browser() {
    HAND_HWND.store(LDOWN_HWND.load(Ordering::Relaxed), Ordering::Relaxed);
    LDOWN_TAB.store(false, Ordering::Relaxed);
    LDOWN_HWND.store(0, Ordering::Relaxed);
    HANDED.store(true, Ordering::Relaxed);
    HANDOVER_REQ.store(true, Ordering::Relaxed);
    logln("[drag] tab press -> handover to browser");
}

/// 浏览器标签拖拽（HANDED）过程中，标签是否已经撕出成独立新窗口：
/// 前台窗口或光标下的顶层窗口 ≠ 原窗口、且与原窗口同进程（msedge.exe / chrome.exe）即认为是新窗口。
/// 没有撕出返回 0。
unsafe fn handed_detached_target(x: i32, y: i32) -> win::HWND {
    let orig = HAND_HWND.load(Ordering::Relaxed);
    if orig == 0 {
        return 0;
    }
    let orig_proc = snap::proc_name(orig);
    if orig_proc.is_empty() {
        return 0;
    }
    let fg = win::GetForegroundWindow();
    // 标签还在原窗口里拖时前景窗口就是原窗口：不能因为光标下恰好压着另一个同进程窗口
    // （第二个 Edge/Chrome 窗口等）就误判成已撕出，否则会吸错窗口。
    if fg == 0 || fg == orig {
        return 0;
    }
    if win::IsWindow(fg) != 0
        && win::IsWindowVisible(fg) != 0
        && snap::proc_name(fg).eq_ignore_ascii_case(&orig_proc)
    {
        return fg;
    }
    // 前景窗口不是原窗口但暂时取不到/不是同进程（拖拽过渡态）：再看光标下的顶层窗口
    let under = snap::root_from_point(x, y);
    if under != 0
        && under != orig
        && win::IsWindow(under) != 0
        && win::IsWindowVisible(under) != 0
        && snap::proc_name(under).eq_ignore_ascii_case(&orig_proc)
    {
        return under;
    }
    0
}

/// 浏览器正在做标签拖拽时出现触发键（右键 / Alt / Shift），且标签还没有撕出成新窗口。
///
/// 发 Esc 取消浏览器的标签拖拽（实测 Edge：被撕出的标签会回到原窗口），
/// 再从最初按下的位置接管成自定义窗口拖动（窗口跟随光标，画布/吸附由 App 处理）。
/// 已撕出成新窗口的情况不走这里（见 handed_detached_target / tick 的注释）。
unsafe fn takeover_from_handed(x: i32, y: i32) -> bool {
    let hwnd = HAND_HWND.load(Ordering::Relaxed);
    if hwnd == 0 {
        return false;
    }
    // 钩子线程与主循环 tick 可能同时/相继看到同一轮触发键：先原子认领，避免重复接管
    if !HANDED.swap(false, Ordering::Relaxed) {
        return false;
    }
    let fg = win::GetForegroundWindow();
    // 标签拖拽可能已撕出新窗口：前台窗口 + 原始窗口都发一份 Esc
    let targets = [fg, hwnd];
    for h in targets {
        if h != 0 {
            win::PostMessageW(h, win::WM_KEYDOWN as u32, win::VK_ESCAPE as usize, 0);
            win::PostMessageW(h, win::WM_KEYUP as u32, win::VK_ESCAPE as usize, 0);
        }
    }
    let (sx, sy) = unpack(LDOWN_POS.load(Ordering::Relaxed));
    if !begin_custom_drag(hwnd, sx, sy) {
        return false;
    }
    if (win::GetAsyncKeyState(win::VK_LBUTTON) as u16 & 0x8000) == 0 {
        // 窄竞态：左键抬起可能已经先到（钩子看到 HANDED=false，没走 custom_drag_end）。
        // 左键已经松开就撤销这次接管，避免 CUSTOM_DRAG 残留、窗口以后粘着光标跑。
        CUSTOM_DRAG.store(false, Ordering::Relaxed);
        DRAG_HWND.store(0, Ordering::Relaxed);
        DRAG_LAST_HWND.store(0, Ordering::Relaxed);
        LAST_DRAG_MOVED.store(false, Ordering::Relaxed);
        return false;
    }
    DRAG_MOVED.store(true, Ordering::Relaxed);
    TAKEOVER_ARMED.store(true, Ordering::Relaxed);
    RMB_CANDIDATE.store(false, Ordering::Relaxed);
    let (ox, oy) = unpack(DRAG_OFF.load(Ordering::Relaxed));
    win::SetWindowPos(
        hwnd,
        0,
        x - ox,
        y - oy,
        0,
        0,
        win::SWP_NOZORDER | win::SWP_NOACTIVATE | win::SWP_NOSIZE,
    );
    LDOWN_TAB.store(false, Ordering::Relaxed);
    logln(&format!(
        "[drag] handed-over tab drag -> Esc cancel & custom drag hwnd={hwnd:#x} ({sx},{sy})"
    ));
    true
}

unsafe fn right_drag_maybe_start(x: i32, y: i32, injected: bool) -> bool {
    if injected && !ALLOW_INJECTED.load(Ordering::Relaxed) {
        return false;
    }
    if SYNTHESIZING.load(Ordering::Relaxed) || win::GetTickCount64() < SYNTH_UNTIL.load(Ordering::Relaxed) {
        return false;
    }
    if CUSTOM_DRAG.load(Ordering::Relaxed) {
        return false;
    }
    if !RMB_CANDIDATE.load(Ordering::Relaxed) {
        return false;
    }
    let Some(lock) = HOOK_CFG.get() else { return false; };
    let Ok(hc) = lock.read() else { return false; };
    if !hc.right_ok {
        return false;
    }
    let (sx, sy) = unpack(RMB_START.load(Ordering::Relaxed));
    let threshold = hc.drag_threshold.max(3);
    if (x - sx).abs() + (y - sy).abs() < threshold {
        return false;
    }
    let hwnd = RMB_HWND.load(Ordering::Relaxed);
    if hwnd == 0 {
        return false;
    }
    RMB_CANDIDATE.store(false, Ordering::Relaxed);
    if !begin_custom_drag(hwnd, sx, sy) {
        return false;
    }
    DRAG_MOVED.store(true, Ordering::Relaxed);
    RMB_DRAGGING.store(true, Ordering::Relaxed);
    MOUSE_DOWN.store(true, Ordering::Relaxed);
    let (ox, oy) = unpack(DRAG_OFF.load(Ordering::Relaxed));
    win::SetWindowPos(
        hwnd,
        0,
        x - ox,
        y - oy,
        0,
        0,
        win::SWP_NOZORDER | win::SWP_NOACTIVATE | win::SWP_NOSIZE,
    );
    logln(&format!(
        "[drag] right-button drag start hwnd={hwnd:#x} class={} ({sx},{sy})",
        snap::class_name(hwnd)
    ));
    true
}

/// 触发键按住时，点在「自绘标题栏/浏览器标签」上（顶部条带且命中 HTCLIENT）：
/// 吞掉左键按下，由我们自己的拖动逻辑移动窗口（SetWindowPos 跟随光标）。
/// 这样 Chrome/Edge 不会启动标签拖拽（撕裂/换位），窗口跟手。
unsafe fn try_tab_drag(hwnd: win::HWND, info: &win::MSLLHOOKSTRUCT) -> bool {
    let injected = info.flags & win::LLMHF_INJECTED != 0;
    if injected && !ALLOW_INJECTED.load(Ordering::Relaxed) {
        return false;
    }
    if SYNTHESIZING.load(Ordering::Relaxed) || win::GetTickCount64() < SYNTH_UNTIL.load(Ordering::Relaxed) {
        return false;
    }
    let Some(lock) = HOOK_CFG.get() else {
        return false;
    };
    let Ok(hc) = lock.read() else {
        return false;
    };
    let trig = hc
        .trigger_vk
        .map_or(false, |vk| (win::GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0)
        || (hc.right_ok && RMOUSE_DOWN.load(Ordering::Relaxed));
    if !trig {
        return false;
    }
    let (x, y) = (info.pt.x, info.pt.y);
    if hwnd == 0 {
        return false;
    }
    if !snap::is_candidate(
        hwnd,
        std::process::id(),
        &hc.exclude_procs,
        hc.exclude_maximized,
        hc.exclude_tool_windows,
    ) {
        return false;
    }
    if !top_band_interceptable(hwnd) {
        return false;
    }
    let (btop, bbot) = top_band_limits(hwnd, &hc);
    if y < btop || y > bbot {
        return false;
    }
    let lp = (((y as isize) & 0xFFFF) << 16) | ((x as isize) & 0xFFFF);
    let mut ht: usize = 0;
    let r = win::SendMessageTimeoutW(
        hwnd,
        win::WM_NCHITTEST,
        0,
        lp,
        win::SMTO_ABORTIFHUNG,
        30,
        &mut ht,
    );
    if r == 0 || ht != win::HTCLIENT as usize {
        return false;
    }

    if !begin_custom_drag(hwnd, x, y) {
        return false;
    }
    // 如果这次是「按住右键 + 左键拖标签」，右键按下已被吞掉：清掉候选标记，
    // 避免松右键时补发一次右键点击（那会弹出上下文菜单）。
    RMB_CANDIDATE.store(false, Ordering::Relaxed);
    logln(&format!(
        "[drag] tab-strip -> custom drag hwnd={hwnd:#x} class={} ({x},{y})",
        snap::class_name(hwnd)
    ));
    true
}

/// 自定义拖动进行中：光标移动时把窗口挪到「光标 - 初始偏移」
/// 左键按下在标签条后出现触发键（Alt/Shift/右键）：从最初的按下位置开始自定义拖动窗口
unsafe fn start_tab_drag_from_ldown(x: i32, y: i32) -> bool {
    let hwnd = LDOWN_HWND.load(Ordering::Relaxed);
    let (sx, sy) = unpack(LDOWN_POS.load(Ordering::Relaxed));
    if hwnd == 0 {
        return false;
    }
    if !begin_custom_drag(hwnd, sx, sy) {
        return false;
    }
    DRAG_MOVED.store(true, Ordering::Relaxed);
    let (ox, oy) = unpack(DRAG_OFF.load(Ordering::Relaxed));
    win::SetWindowPos(
        hwnd,
        0,
        x - ox,
        y - oy,
        0,
        0,
        win::SWP_NOZORDER | win::SWP_NOACTIVATE | win::SWP_NOSIZE,
    );
    LDOWN_TAB.store(false, Ordering::Relaxed);
    LDOWN_HWND.store(0, Ordering::Relaxed);
    RMB_CANDIDATE.store(false, Ordering::Relaxed);
    logln(&format!(
        "[drag] tab strip press -> custom drag hwnd={hwnd:#x} ({sx},{sy})"
    ));
    true
}

unsafe fn custom_drag_move(x: i32, y: i32) {
    if !CUSTOM_DRAG.load(Ordering::Relaxed) {
        return;
    }
    if !DRAG_MOVED.load(Ordering::Relaxed) {
        let (sx, sy) = unpack(DRAG_START.load(Ordering::Relaxed));
        if (x - sx).abs() + (y - sy).abs() < 4 {
            return;
        }
        DRAG_MOVED.store(true, Ordering::Relaxed);
    }
    let hwnd = DRAG_HWND.load(Ordering::Relaxed);
    if hwnd == 0 || win::IsWindow(hwnd) == 0 {
        return;
    }
    let (ox, oy) = unpack(DRAG_OFF.load(Ordering::Relaxed));
    win::SetWindowPos(
        hwnd,
        0,
        x - ox,
        y - oy,
        0,
        0,
        win::SWP_NOZORDER | win::SWP_NOACTIVATE | win::SWP_NOSIZE,
    );
}

/// 自定义拖动结束：没移动过（只是一次点击）就把点击补发给窗口
unsafe fn custom_drag_end(x: i32, y: i32) {
    if !CUSTOM_DRAG.swap(false, Ordering::Relaxed) {
        return;
    }
    let moved = DRAG_MOVED.swap(false, Ordering::Relaxed);
    LAST_DRAG_MOVED.store(moved, Ordering::Relaxed);
    DRAG_HWND.store(0, Ordering::Relaxed);
    if moved {
        logln(&format!("[drag] custom drag end ({x},{y})"));
        return;
    }
    // 没移动：还原成一次普通左键点击（由 tick 分两拍补发 down/up，模拟真实点击的间隔；
    // 钩子看到 SYNTH_UNTIL 期间的注入事件不再转换）
    SYNTH_KIND.store(1, Ordering::Relaxed);
    SYNTH_UNTIL.store(win::GetTickCount64() + 1500, Ordering::Relaxed);
    SYNTH_AT.store(win::GetTickCount64() + 20, Ordering::Relaxed);
    SYNTH_PENDING.store(1, Ordering::Relaxed);
}

unsafe extern "system" fn mouse_proc(code: i32, wp: win::WPARAM, lp: win::LPARAM) -> win::LRESULT {
    let mut swallow = false;
    if code >= 0 {
        let info = &*(lp as *const win::MSLLHOOKSTRUCT);
        match wp {
            win::WM_LBUTTONDOWN => {
                MOUSE_PACK.store(pack(info.pt.x, info.pt.y), Ordering::Relaxed);
                MOUSE_DOWN.store(true, Ordering::Relaxed);
                let injected = info.flags & win::LLMHF_INJECTED != 0;
                let synth = injected && win::GetTickCount64() < SYNTH_UNTIL.load(Ordering::Relaxed);
                if !synth {
                    LDOWN_TAB.store(false, Ordering::Relaxed);
                    LDOWN_HWND.store(0, Ordering::Relaxed);
                    LDOWN_IN_REGION.store(false, Ordering::Relaxed);
                    HANDED.store(false, Ordering::Relaxed);
                    HAND_HWND.store(0, Ordering::Relaxed);
                    HAND_DETACHED.store(0, Ordering::Relaxed);
                    let hwnd = snap::root_from_point(info.pt.x, info.pt.y);
                    let mut took = false;
                    if try_tab_drag(hwnd, info) {
                        swallow = true;
                        took = true;
                        LDOWN_IN_REGION.store(true, Ordering::Relaxed);
                    }
                    if !took {
                        if let Some(lock) = HOOK_CFG.get() {
                            if let Ok(hc) = lock.read() {
                                if in_drag_region(hwnd, info.pt.x, info.pt.y, &hc) {
                                    LDOWN_IN_REGION.store(true, Ordering::Relaxed);
                                }
                                if hc.intercept_tabs && tab_strip_at(hwnd, info.pt.x, info.pt.y, &hc) {
                                    // 浏览器标签条：先把这次左键按下接管下来。
                                    // 出现触发键 -> 窗口跟随光标拖动并吸附；没有触发键、开始拖动 -> 交还浏览器；
                                    // 只是点击 -> 抬起时补发一次普通左键点击（切换标签）。
                                    LDOWN_HWND.store(hwnd, Ordering::Relaxed);
                                    LDOWN_POS.store(pack(info.pt.x, info.pt.y), Ordering::Relaxed);
                                    LDOWN_TAB.store(true, Ordering::Relaxed);
                                    swallow = true;
                                }
                            }
                        }
                    }
                }
                if VERBOSE.load(Ordering::Relaxed) {
                    logln(&format!("[hook] LDOWN ({},{})", info.pt.x, info.pt.y));
                }
            }
            win::WM_LBUTTONUP => {
                MOUSE_PACK.store(pack(info.pt.x, info.pt.y), Ordering::Relaxed);
                MOUSE_DOWN.store(false, Ordering::Relaxed);
                let was_tab = LDOWN_TAB.swap(false, Ordering::Relaxed);
                LDOWN_HWND.store(0, Ordering::Relaxed);
                LDOWN_IN_REGION.store(false, Ordering::Relaxed);
                HAND_HWND.store(0, Ordering::Relaxed);
                let handed = HANDED.swap(false, Ordering::Relaxed);
                if handed {
                    // 已交还浏览器：抬起照常传给它，结束浏览器自己的标签拖拽（排序 / 撕出窗口）
                } else {
                    let had_custom = CUSTOM_DRAG.load(Ordering::Relaxed);
                    custom_drag_end(info.pt.x, info.pt.y);
                    if !had_custom && was_tab {
                        // 只是点击标签（没有移动）：补发一次普通左键点击（切换标签）
                        SYNTH_KIND.store(1, Ordering::Relaxed);
                        SYNTH_UNTIL.store(win::GetTickCount64() + 1500, Ordering::Relaxed);
                        SYNTH_AT.store(win::GetTickCount64() + 20, Ordering::Relaxed);
                        SYNTH_PENDING.store(1, Ordering::Relaxed);
                        swallow = true;
                    }
                }
                if VERBOSE.load(Ordering::Relaxed) {
                    logln(&format!("[hook] LUP ({},{})", info.pt.x, info.pt.y));
                }
            }
            win::WM_MOUSEMOVE => {
                MOUSE_PACK.store(pack(info.pt.x, info.pt.y), Ordering::Relaxed);
                if RMB_DRAGGING.load(Ordering::Relaxed) || CUSTOM_DRAG.load(Ordering::Relaxed) {
                    custom_drag_move(info.pt.x, info.pt.y);
                } else if MOUSE_DOWN.load(Ordering::Relaxed) && LDOWN_TAB.load(Ordering::Relaxed) {
                    // 左键按在标签条上并开始拖动：
                    //   有触发键（Alt/Shift/右键）→ 窗口由我们移动（光标跟随），画布显示 + 松手吸附；
                    //   没有触发键 → 交还浏览器做原生标签拖拽（排序 / 撕出窗口）。
                    let (sx, sy) = unpack(LDOWN_POS.load(Ordering::Relaxed));
                    let moved = (info.pt.x - sx).abs() + (info.pt.y - sy).abs();
                    let (drag_th, handover_th, trig) = HOOK_CFG
                        .get()
                        .and_then(|l| {
                            l.read().ok().map(|hc| {
                                (
                                    hc.drag_threshold.max(3),
                                    hc.tab_handover_px.max(4),
                                    cfg_trigger_active(&hc),
                                )
                            })
                        })
                        .unwrap_or((3, 10, false));
                    if trig {
                        // 触发键（Alt/Shift/右键）在场：移动一点就开始窗口拖动
                        if moved >= drag_th {
                            start_tab_drag_from_ldown(info.pt.x, info.pt.y);
                        }
                    } else if moved >= handover_th {
                        // 没按触发键：只有明显拖动（超过 tab_handover_px）才把按下交还浏览器做原生标签拖拽；
                        // 小于这个距离的抖动/点击不交还，松手时按「点击标签」补发点击（不会误触发拖动）
                        handover_to_browser();
                    }
                } else if MOUSE_DOWN.load(Ordering::Relaxed) && HANDED.load(Ordering::Relaxed) {
                    // 已交还浏览器做标签拖拽；这时出现触发键 → Esc 取消浏览器拖拽并接管成窗口拖动
                    let trig = HOOK_CFG.get().map_or(false, |l| {
                        l.read().map_or(false, |hc| cfg_trigger_active(&hc))
                    });
                    if trig {
                        let det = handed_detached_target(info.pt.x, info.pt.y);
                        if det != 0 {
                            // 撕出的新窗口：保持浏览器原生拖拽，只记下吸附目标并让 App 武装画布
                            HAND_DETACHED.store(det, Ordering::Relaxed);
                            TAKEOVER_ARMED.store(true, Ordering::Relaxed);
                        } else {
                            takeover_from_handed(info.pt.x, info.pt.y);
                        }
                    }
                } else if RMOUSE_DOWN.load(Ordering::Relaxed) && !MOUSE_DOWN.load(Ordering::Relaxed) {
                    // 右键先按下的拖动：落点在标题栏/标签条时开始自定义拖动
                    right_drag_maybe_start(
                        info.pt.x,
                        info.pt.y,
                        info.flags & win::LLMHF_INJECTED != 0,
                    );
                }
            }
            win::WM_RBUTTONDOWN => {
                MOUSE_PACK.store(pack(info.pt.x, info.pt.y), Ordering::Relaxed);
                RMOUSE_DOWN.store(true, Ordering::Relaxed);
                let injected = info.flags & win::LLMHF_INJECTED != 0;
                let synth = injected && win::GetTickCount64() < SYNTH_UNTIL.load(Ordering::Relaxed);
                if VERBOSE.load(Ordering::Relaxed) {
                    logln(&format!(
                        "[hook] RDOWN ({},{}) inj={} ldown={} handed={}",
                        info.pt.x,
                        info.pt.y,
                        injected as u8,
                        MOUSE_DOWN.load(Ordering::Relaxed) as u8,
                        HANDED.load(Ordering::Relaxed) as u8
                    ));
                }
                RMB_CANDIDATE.store(false, Ordering::Relaxed);
                SWALLOW_RUP.store(false, Ordering::Relaxed);
                if !synth {
                    let mut taken = false;
                    // 左键已按在标签条上（我们接管中），这时按下右键（触发键）：
                    // 直接开始自定义拖动窗口（Chrome 没收到左键按下，不会启动标签拖拽）。
                    let left_drag_owned = LDOWN_IN_REGION.load(Ordering::Relaxed)
                        || CUSTOM_DRAG.load(Ordering::Relaxed)
                        || HANDED.load(Ordering::Relaxed)
                        || RMB_DRAGGING.load(Ordering::Relaxed);
                    if left_drag_owned
                        && !(injected && !ALLOW_INJECTED.load(Ordering::Relaxed))
                    {
                        // 左键按在标题栏/标签条（或已被我们接管拖动）期间按下右键：只把它当触发键
                        // （RMOUSE_DOWN 已在上面置位），吞掉右键按下避免弹菜单；不要再走「右键单独拖动 /
                        // 右键点击补发」那条路。普通内容区的左键+右键不在这里吞，避免抢别的软件手势。
                        swallow = true;
                        taken = true;
                        SWALLOW_RUP.store(true, Ordering::Relaxed);
                        if HANDED.load(Ordering::Relaxed) {
                            let right_ok = HOOK_CFG.get().map_or(false, |l| {
                                l.read().map_or(false, |hc| hc.right_ok)
                            });
                            if right_ok {
                                let det = handed_detached_target(info.pt.x, info.pt.y);
                                if det != 0 {
                                    // 已撕出成独立新窗口：不发 Esc（会回并），不抢原生拖拽，
                                    // 只记下新窗口作为松手吸附目标
                                    HAND_DETACHED.store(det, Ordering::Relaxed);
                                    TAKEOVER_ARMED.store(true, Ordering::Relaxed);
                                } else {
                                    takeover_from_handed(info.pt.x, info.pt.y);
                                }
                            }
                        }
                    }
                    if !taken {
                        RMB_START.store(pack(info.pt.x, info.pt.y), Ordering::Relaxed);
                        let hwnd = snap::root_from_point(info.pt.x, info.pt.y);
                        RMB_HWND.store(hwnd, Ordering::Relaxed);
                        RMB_DRAGGING.store(false, Ordering::Relaxed);
                        let cand = !(injected && !ALLOW_INJECTED.load(Ordering::Relaxed))
                            && HOOK_CFG.get().map_or(false, |lock| {
                                lock.read().map_or(false, |hc| {
                                    hc.right_ok && in_drag_region(hwnd, info.pt.x, info.pt.y, &hc)
                                })
                            });
                        RMB_CANDIDATE.store(cand, Ordering::Relaxed);
                        if cand {
                            // 落在标题栏/标签条：先吞掉右键按下；若没拖动，抬起时补发右键点击
                            swallow = true;
                        }
                    }
                }
            }
            win::WM_RBUTTONUP => {
                MOUSE_PACK.store(pack(info.pt.x, info.pt.y), Ordering::Relaxed);
                RMOUSE_DOWN.store(false, Ordering::Relaxed);
                let injected = info.flags & win::LLMHF_INJECTED != 0;
                let synth = injected && win::GetTickCount64() < SYNTH_UNTIL.load(Ordering::Relaxed);
                if SWALLOW_RUP.swap(false, Ordering::Relaxed) {
                    // 右键按下已作为触发键吞掉 → 抬起同样不放行，避免浏览器误弹右键菜单
                    RMB_CANDIDATE.store(false, Ordering::Relaxed);
                    swallow = true;
                } else if !synth {
                    if RMB_DRAGGING.swap(false, Ordering::Relaxed) {
                        RMB_CANDIDATE.store(false, Ordering::Relaxed);
                        custom_drag_end(info.pt.x, info.pt.y);
                        MOUSE_DOWN.store(false, Ordering::Relaxed);
                        swallow = true;
                    } else if RMB_CANDIDATE.swap(false, Ordering::Relaxed) {
                        // 只按了右键没有移动：补发一次右键点击，使上下文菜单照常弹出
                        SYNTH_KIND.store(2, Ordering::Relaxed);
                        SYNTH_UNTIL.store(win::GetTickCount64() + 1500, Ordering::Relaxed);
                        SYNTH_AT.store(win::GetTickCount64() + 30, Ordering::Relaxed);
                        SYNTH_PENDING.store(1, Ordering::Relaxed);
                        logln(&format!(
                            "[drag] right click replay queued ({},{})",
                            info.pt.x, info.pt.y
                        ));
                        swallow = true;
                    }
                }
            }
            _ => {}
        }
    }
    if swallow {
        return 1;
    }
    win::CallNextHookEx(0, code, wp, lp)
}

unsafe fn win_key_down() -> bool {
    (win::GetAsyncKeyState(win::VK_LWIN) as u16 & 0x8000 != 0)
        || (win::GetAsyncKeyState(win::VK_RWIN) as u16 & 0x8000 != 0)
}

unsafe extern "system" fn keyboard_proc(code: i32, wp: win::WPARAM, lp: win::LPARAM) -> win::LRESULT {
    if code >= 0 && (wp == win::WM_KEYDOWN || wp == win::WM_SYSKEYDOWN) {
        let kb = &*(lp as *const win::KBDLLHOOKSTRUCT);
        let vk = kb.vkCode as i32;
        let dir = match vk {
            win::VK_LEFT => Some((-1, 0)),
            win::VK_RIGHT => Some((1, 0)),
            win::VK_UP => Some((0, -1)),
            win::VK_DOWN => Some((0, 1)),
            _ => None,
        };
        if let Some((dx, dy)) = dir {
            if win_key_down() {
                if let Some(mut ctx) = hotkey_ctx().try_lock().ok() {
                    let horizontal = dx != 0;
                    let allowed = ctx.enabled && ((horizontal && ctx.horizontal) || (!horizontal && ctx.vertical));
                    if allowed {
                        let hwnd = win::GetForegroundWindow();
                        if hwnd != 0 {
                            if let Some(cur) = snap::zone_of_window(&ctx.zones, hwnd) {
                                if let Some(next) = zones::neighbor(&ctx.zones, cur, dx, dy) {
                                    if snap::snap_to(hwnd, ctx.zones[next]) {
                                        drop(ctx);
                                        return 1; // 吞掉 Win+方向，阻止系统 Aero Snap
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    win::CallNextHookEx(0, code, wp, lp)
}

// ---------------- 消息窗口 ----------------

const MSG_CLASS: &str = "ZoneKitMsgWnd";
const TRAY_ID: u32 = 0x5A4B;
/// 托盘图标所在的消息窗句柄（气泡通知用）
static TRAY_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
const WM_TRAY: win::UINT = win::WM_APP + 1;
/// 托盘图标是否已成功加入通知区
static TRAY_OK: AtomicBool = AtomicBool::new(false);
/// 失败后下一次重试的时间点（GetTickCount64 毫秒）
static TRAY_RETRY_AT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static TRAY_TRIES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// 缓存的 HICON：重试时不再重复 LoadImage
static TRAY_ICON: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
/// RegisterWindowMessageW("TaskbarCreated") 的返回值；explorer 重启/任务栏重建时会广播
static WM_TASKBARCREATED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// 优先用 exe 同目录的 zonekit.ico（用户可自行替换），缺失时回退系统默认图标
fn load_app_icon() -> isize {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let ico = dir.join("zonekit.ico");
            if ico.exists() {
                let w = win::wide(&ico.to_string_lossy());
                let h = unsafe {
                    win::LoadImageW(
                        0,
                        w.as_ptr(),
                        win::IMAGE_ICON,
                        0,
                        0,
                        win::LR_LOADFROMFILE | win::LR_DEFAULTSIZE,
                    )
                };
                if h != 0 {
                    logln("[zonekit] tray icon: zonekit.ico");
                    return h;
                }
            }
        }
    }
    unsafe { win::LoadIconW(0, win::IDI_APPLICATION) }
}

unsafe fn tray_add(hwnd: win::HWND) {
    TRAY_HWND.store(hwnd, Ordering::Relaxed);
    let mut nid = win::NOTIFYICONDATAW::default();
    nid.hWnd = hwnd;
    nid.uID = TRAY_ID;
    nid.uFlags = win::NIF_MESSAGE | win::NIF_ICON | win::NIF_TIP;
    nid.uCallbackMessage = WM_TRAY;
    let mut hicon = TRAY_ICON.load(Ordering::Relaxed);
    if hicon == 0 {
        hicon = load_app_icon();
        TRAY_ICON.store(hicon, Ordering::Relaxed);
    }
    nid.hIcon = hicon;
    let tip = win::wide("zonekit 右键：设置 / 重载 / 预览 / 退出");
    let n = tip.len().min(127);
    nid.szTip[..n].copy_from_slice(&tip[..n]);
    if win::Shell_NotifyIconW(win::NIM_ADD, &nid) != 0 {
        TRAY_OK.store(true, Ordering::Relaxed);
        TRAY_TRIES.store(0, Ordering::Relaxed);
        logln("[zonekit] tray added, loop tick=16ms");
    } else {
        // 开机自启时 explorer 可能还没把通知区建好 → Shell_NotifyIconW 失败。
        // 置失败标记，由主循环每 500ms 重试，直到成功为止（不阻塞主线程）。
        TRAY_OK.store(false, Ordering::Relaxed);
        let n = TRAY_TRIES.fetch_add(1, Ordering::Relaxed) + 1;
        TRAY_RETRY_AT.store(win::GetTickCount64() + 500, Ordering::Relaxed);
        if n == 1 || n % 20 == 0 {
            logln(&format!(
                "[zonekit] tray add FAILED (Shell_NotifyIcon=0, try #{n}), retry in 500ms"
            ));
        }
    }
}

/// 主循环每 tick 调用：托盘添加失败就每 500ms 重试一次，直到成功
unsafe fn tray_tick(hwnd: win::HWND) {
    if hwnd == 0 || TRAY_OK.load(Ordering::Relaxed) {
        return;
    }
    if win::GetTickCount64() >= TRAY_RETRY_AT.load(Ordering::Relaxed) {
        tray_add(hwnd);
    }
}

unsafe fn tray_remove(hwnd: win::HWND) {
    let mut nid = win::NOTIFYICONDATAW::default();
    nid.hWnd = hwnd;
    nid.uID = TRAY_ID;
    win::Shell_NotifyIconW(win::NIM_DELETE, &nid);
}

/// 托盘气泡通知（一键更新结果反馈）
unsafe fn tray_notify(title: &str, text: &str, error: bool) {
    let hwnd = TRAY_HWND.load(Ordering::Relaxed);
    if hwnd == 0 {
        return;
    }
    let mut nid = win::NOTIFYICONDATAW::default();
    nid.hWnd = hwnd;
    nid.uID = TRAY_ID;
    nid.uFlags = win::NIF_INFO;
    nid.dwInfoFlags = if error { 0x3 } else { 0x1 }; // NIIF_ERROR / NIIF_INFO
    let t = win::wide(title);
    let n = t.len().min(63);
    nid.szInfoTitle[..n].copy_from_slice(&t[..n]);
    let s = win::wide(text);
    let m = s.len().min(255);
    nid.szInfo[..m].copy_from_slice(&s[..m]);
    win::Shell_NotifyIconW(win::NIM_MODIFY, &nid);
}

/// 托盘 / 设置页的「一键更新」：后台检查最新 Release，有新版就下载并替换重启；都有气泡反馈
fn update_oneclick() {
    std::thread::spawn(|| {
        logln("[update] 一键更新：开始检查最新 Release");
        match update::update_now() {
            Ok(msg) => {
                logln(&format!("[update] 一键更新：{msg}"));
                unsafe {
                    tray_notify("ZoneKit 更新", &msg, false);
                }
            }
            Err(e) => {
                logln(&format!("[update] 一键更新失败：{e}"));
                unsafe {
                    tray_notify("ZoneKit 更新失败", &e, true);
                }
            }
        }
    });
}

unsafe fn show_menu(hwnd: win::HWND) {
    let menu = win::CreatePopupMenu();
    if menu == 0 {
        return;
    }
    for (text, id) in [
        ("打开配置 config.toml", 1usize),
        ("重载配置", 2),
        ("预览画布（3 秒）", 3),
        ("设置…（浏览器）", 6),
        ("检查更新（打开 Releases）", 5),
        ("一键更新（检查并升级）", 7),
        ("退出 zonekit", 4),
    ] {
        let w = win::wide(text);
        win::AppendMenuW(menu, win::MF_STRING, id, w.as_ptr());
    }
    let mut pt = win::POINT::default();
    win::GetCursorPos(&mut pt);
    win::SetForegroundWindow(hwnd);
    let cmd = win::TrackPopupMenu(
        menu,
        win::TPM_RIGHTBUTTON | win::TPM_RETURNCMD,
        pt.x,
        pt.y,
        0,
        hwnd,
        std::ptr::null(),
    );
    win::DestroyMenu(menu);
    match cmd {
        1 => open_config(),
        2 => {
            if let Ok(mut a) = app().try_lock() {
                a.reload();
            }
        }
        3 => {
            if let Ok(mut a) = app().try_lock() {
                a.preview();
            }
        }
        4 => win::PostQuitMessage(0),
        5 => open_url("https://github.com/liusm640/zonekit/releases/latest"),
        6 => settings::open_in_browser(),
        7 => update_oneclick(),
        _ => {}
    }
}

unsafe extern "system" fn msg_proc(hwnd: win::HWND, msg: win::UINT, wp: win::WPARAM, lp: win::LPARAM) -> win::LRESULT {
    // explorer 重启/任务栏重建后，原来的托盘图标会消失；收到 TaskbarCreated 广播后补回来
    let tb = WM_TASKBARCREATED.load(Ordering::Relaxed);
    if tb != 0 && msg == tb {
        logln("[zonekit] TaskbarCreated -> tray_add");
        tray_add(hwnd);
        return 0;
    }
    match msg {
        win::WM_TIMER => {
            static ONCE: AtomicBool = AtomicBool::new(false);
            match app().try_lock() {
                Ok(mut a) => a.tick(),
                Err(_) => {
                    if !ONCE.swap(true, Ordering::Relaxed) {
                        logln("[app] timer: lock busy");
                    }
                }
            }
            0
        }
        win::WM_DISPLAYCHANGE | win::WM_SETTINGCHANGE | win::WM_DPICHANGED => {
            if let Ok(mut a) = app().try_lock() {
                // RDP 连接/分辨率变化会连续来几条消息，抓完抖动期再重载
                a.reload_at = Some(Instant::now() + Duration::from_millis(800));
                logln("[app] display change -> reload in 800ms");
            }
            0
        }
        x if x == WM_TRAY => {
            if lp as u32 == win::WM_RBUTTONUP_MSG {
                unsafe { show_menu(hwnd) };
            }
            0
        }
        win::WM_COMMAND => {
            let id = (wp & 0xFFFF) as u32;
            unsafe {
                if id >= 1 && id <= 7 {
                    // 复用菜单分支
                    match id {
                        1 => open_config(),
                        2 => {
                            if let Ok(mut a) = app().try_lock() {
                                a.reload();
                            }
                        }
                        3 => {
                            if let Ok(mut a) = app().try_lock() {
                                a.preview();
                            }
                        }
                        4 => win::PostQuitMessage(0),
                        5 => open_url("https://github.com/liusm640/zonekit/releases/latest"),
                        6 => settings::open_in_browser(),
                        7 => update_oneclick(),
                        _ => {}
                    }
                }
            }
            0
        }
        win::WM_DESTROY => {
            win::PostQuitMessage(0);
            0
        }
        _ => win::DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// 无控制台：所有诊断同时写 %LOCALAPPDATA%\zonekit\zonekit.log
fn logln(msg: &str) {
    use std::io::Write;
    use std::sync::{Mutex, OnceLock};
    static FILE: OnceLock<Mutex<Option<std::fs::File>>> = OnceLock::new();
    let slot = FILE.get_or_init(|| {
        let path = std::env::var("LOCALAPPDATA")
            .map(|d| std::path::Path::new(&d).join("zonekit").join("zonekit.log"))
            .unwrap_or_else(|_| std::path::PathBuf::from("zonekit.log"));
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        // 日志轮转：超过 2 MiB 就把旧日志归档成 zonekit.log.1
        if let Ok(meta) = std::fs::metadata(&path) {
            if meta.len() > 2 * 1024 * 1024 {
                let _ = std::fs::rename(&path, path.with_extension("log.1"));
            }
        }
        Mutex::new(
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
                .ok(),
        )
    });
    if let Ok(mut guard) = slot.lock() {
        if let Some(f) = guard.as_mut() {
            let _ = writeln!(f, "{msg}");
        }
    }
}

macro_rules! out {
    ($($arg:tt)*) => {{ logln(&format!($($arg)*)); }};
}

pub const DEFAULT_CONFIG_TOML: &str = include_str!("../config.toml");

pub fn open_url(url: &str) {
    unsafe {
        let u = win::wide(url);
        let op = win::wide("open");
        win::ShellExecuteW(
            0,
            op.as_ptr(),
            u.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            win::SW_SHOWNORMAL,
        );
    }
    logln(&format!("[app] open url {url}"));
}

/// 用记事本打开配置（不依赖 .toml 文件关联）
fn open_config() {
    unsafe {
        let path = ensure_config();
        let exe = win::wide("notepad.exe");
        let params = win::wide(&format!("\"{}\"", path.to_string_lossy()));
        let op = win::wide("open");
        win::ShellExecuteW(
            0,
            op.as_ptr(),
            exe.as_ptr(),
            params.as_ptr(),
            std::ptr::null(),
            win::SW_SHOWNORMAL,
        );
    }
    logln("[app] open config in notepad");
}

/// 保证配置文件存在（首次运行就写一份带注释的默认配置）
fn ensure_config() -> PathBuf {
    let p = config_path();
    if !p.exists() {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&p, DEFAULT_CONFIG_TOML);
    }
    p
}

type WtsQueryFn = unsafe extern "system" fn(
    isize,
    u32,
    u32,
    *mut *mut u16,
    *mut u32,
) -> i32;

/// 当前会话连接状态：0 = WTSActive，其它（4=Disconnected 等）表示这个会话已经不在前台了。
fn session_connect_state() -> i32 {
    use std::sync::OnceLock;
    static FN: OnceLock<usize> = OnceLock::new();
    let addr = *FN.get_or_init(|| {
        win::proc_addr("wtsapi32.dll", "WTSQuerySessionInformationW") as usize
    });
    if addr == 0 {
        return 0; // 查不到就当作活跃，绝不误退
    }
    let f: WtsQueryFn = unsafe { std::mem::transmute(addr) };
    let mut buf: *mut u16 = std::ptr::null_mut();
    let mut bytes: u32 = 0;
    let ok = unsafe { f(0, 0xFFFF_FFFF, 8 /* WTSConnectState */, &mut buf, &mut bytes) };
    if ok == 0 || buf.is_null() || bytes < 4 {
        return 0;
    }
    let state = unsafe { *(buf as *const i32) };
    unsafe {
        win::LocalFree(buf as isize);
    }
    state
}

fn monitors_sig(ms: &[zones::Monitor]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for m in ms {
        m.device.hash(&mut h);
        m.work.l.hash(&mut h);
        m.work.t.hash(&mut h);
        m.work.r.hash(&mut h);
        m.work.b.hash(&mut h);
        m.full.l.hash(&mut h);
        m.full.t.hash(&mut h);
        m.full.r.hash(&mut h);
        m.full.b.hash(&mut h);
        m.dpi.hash(&mut h);
    }
    h.finish()
}

pub fn config_path() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        let dir = exe.parent().map(|p| p.to_path_buf()).unwrap_or_default();
        let beside = dir.join("config.toml");
        if beside.exists() {
            return beside;
        }
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        let p = PathBuf::from(appdata).join("zonekit").join("config.toml");
        if p.exists() {
            return p;
        }
    }
    PathBuf::from("config.toml")
}

/// 守护模式：由脱离 DSH 进程树的启动方式（WMI / 登录项）拉起，
/// 每 2 秒看一眼主实例在不在（靠单实例 mutex 探测），不在就把它拉起来。
fn watchdog_loop() {
    use std::process::Command;
    use std::time::Duration;

    let watchdog_mutex = win::wide("Local\\zonekit_watchdog");
    let m = unsafe { win::CreateMutexW(std::ptr::null(), 0, watchdog_mutex.as_ptr()) };
    if m != 0 && unsafe { win::GetLastError() } == 183 {
        logln("[watchdog] already running");
        return;
    }
    logln("[watchdog] started");

    let exe = std::env::current_exe().unwrap_or_else(|_| std::path::PathBuf::from("zonekit.exe"));
    loop {
        let name = win::wide("Local\\zonekit_single_instance");
        let probe = unsafe { win::CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        let mut running = false;
        if probe != 0 {
            running = unsafe { win::GetLastError() } == 183;
            unsafe { win::CloseHandle(probe) };
        }
        let marker = config_path().with_file_name("zonekit.takeover");
        if !running || marker.exists() {
            match Command::new(&exe).spawn() {
                Ok(mut child) => {
                    logln(&format!(
                        "[watchdog] started zonekit pid={} takeover={}",
                        child.id(),
                        marker.exists()
                    ));
                    // 等子进程退出再继续（接管时子进程会结束旧实例并常驻，wait 阻塞在这里是期望行为）
                    let _ = child.wait();
                }
                Err(e) => logln(&format!("[watchdog] spawn failed: {e}")),
            }
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

/// 结束其它 zonekit.exe 进程（只用于升级接管；调用方应为更高权限实例）
fn kill_other_instances() {
    let self_pid = std::process::id();
    unsafe {
        let snap = win::CreateToolhelp32Snapshot(win::TH32CS_SNAPPROCESS, 0);
        if snap == 0 || snap == -1isize {
            return;
        }
        let mut pe: win::PROCESSENTRY32W = std::mem::zeroed();
        pe.dwSize = std::mem::size_of::<win::PROCESSENTRY32W>() as u32;
        // 先找自己的父进程（watchdog），不能把它也杀掉
        let mut parent_pid = 0u32;
        let mut ok = win::Process32FirstW(snap, &mut pe) != 0;
        while ok {
            if pe.th32ProcessID == self_pid {
                parent_pid = pe.th32ParentProcessID;
                break;
            }
            ok = win::Process32NextW(snap, &mut pe) != 0;
        }
        ok = win::Process32FirstW(snap, &mut pe) != 0;
        while ok {
            let name: String = {
                let end = pe.szExeFile.iter().position(|&c| c == 0).unwrap_or(pe.szExeFile.len());
                String::from_utf16_lossy(&pe.szExeFile[..end])
            };
            if name.eq_ignore_ascii_case("zonekit.exe")
                && pe.th32ProcessID != self_pid
                && pe.th32ProcessID != parent_pid
            {
                let h = win::OpenProcess(0x0001 /* PROCESS_TERMINATE */, 0, pe.th32ProcessID);
                if h != 0 {
                    let r = win::TerminateProcess(h, 0);
                    win::CloseHandle(h);
                    logln(&format!(
                        "[zonekit] terminate old pid={} ok={}",
                        pe.th32ProcessID, r
                    ));
                }
            }
            ok = win::Process32NextW(snap, &mut pe) != 0;
        }
        win::CloseHandle(snap);
    }
}

fn main() {
    unsafe {
        SetUnhandledExceptionFilter(Some(crash_filter));
    }
    std::panic::set_hook(Box::new(|info| {
        logln(&format!("[panic] {info}"));
    }));
    unsafe {
        win::SetProcessDpiAwarenessContext(-4); // PER_MONITOR_AWARE_V2
    }
    let cfg_path = ensure_config();
    let cfg = Config::load(&cfg_path);
    out!("[zonekit] config: {}", cfg_path.display());
    out!(
        "[zonekit] zones={} trigger={} hotkeys={}",
        cfg.zones.len(),
        cfg.trigger.key,
        cfg.hotkeys.enabled
    );

    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "-v" || a == "--verbose") {
        VERBOSE.store(true, Ordering::Relaxed);
    }
    // 隐藏测试开关：允许注入的模拟输入也触发标签拖动转换（正常使用不需要）
    if args.iter().any(|a| a == "--allow-injected") {
        ALLOW_INJECTED.store(true, Ordering::Relaxed);
    }
    if args.iter().any(|a| a == "--watchdog") {
        watchdog_loop();
        return;
    }
    if args.iter().any(|a| a == "--open-config") {
        open_config();
        return;
    }
    if args.iter().any(|a| a == "--settings") {
        settings::open_in_browser();
        return;
    }
    if let Some(pos) = args.iter().position(|a| a == "--settings-serve") {
        let secs: u64 = args.get(pos + 1).and_then(|v| v.parse().ok()).unwrap_or(30);
        settings::start();
        match settings::url() {
            Some(u) => out!("[settings] {u}"),
            None => out!("[settings] failed to start"),
        }
        std::thread::sleep(Duration::from_secs(secs));
        return;
    }

    if let Some(pos) = args.iter().position(|a| a == "--pick") {
        let x: i32 = args.get(pos + 1).and_then(|v| v.parse().ok()).unwrap_or(0);
        let y: i32 = args.get(pos + 2).and_then(|v| v.parse().ok()).unwrap_or(0);
        let mons = zones::monitors();
        if let Some(mon) = mons.first() {
            let zs = zones::zones_px(cfg.zones_for(&mon.device), mon.work, cfg.canvas.gap, cfg.canvas.overlap_px);
            logln(&format!("pick ({x},{y}) huge_ratio={} radius={}",
                cfg.canvas.huge_zone_ratio, cfg.canvas.huge_zone_center_radius));
            for (i, z) in zs.iter().enumerate() {
                let d = (((x as f64) - z.cx()).powi(2) + ((y as f64) - z.cy()).powi(2)).sqrt();
                logln(&format!("  zone {} rect=({},{},{},{}) center=({:.0},{:.0}) d={:.0} area={}",
                    i + 1, z.l, z.t, z.r, z.b, z.cx(), z.cy(), d, z.area()));
            }
            let idx = zones::pick_nearest(&zs, x, y, cfg.canvas.huge_zone_ratio, cfg.canvas.huge_zone_center_radius);
            logln(&format!("=> picked zone {:?}", idx.map(|i| i + 1)));
        }
        return;
    }

    if let Some(pos) = args.iter().position(|a| a == "--snap") {
        // 诊断：--snap <hwnd> <zone 1-based> 把指定窗口吸附到当前显示器该分区并打印前后矩形
        let h_s = args.get(pos + 1).cloned().unwrap_or_default();
        let hwnd: isize = if let Some(x) = h_s.strip_prefix("0x") {
            isize::from_str_radix(x, 16).unwrap_or(0)
        } else {
            h_s.parse().unwrap_or(0)
        };
        let zi: usize = args.get(pos + 2).and_then(|v| v.parse().ok()).unwrap_or(1);
        let mons = zones::monitors();
        if hwnd == 0 || mons.is_empty() {
            out!("[snap] bad args hwnd={hwnd}");
            return;
        }
        let mon = mons.first().unwrap().clone();
        let zs = zones::zones_px(cfg.zones_for(&mon.device), mon.work, cfg.canvas.gap, cfg.canvas.overlap_px);
        let wr0 = snap::window_rect(hwnd);
        let vr0 = snap::visible_rect(hwnd);
        out!("[snap] before wr={wr0:?} vr={vr0:?}");
        if let Some(z) = zs.get(zi.saturating_sub(1)).copied() {
            out!("[snap] zone {zi} rect=({},{},{},{}) {}x{}", z.l, z.t, z.r, z.b, z.w(), z.h());
            let ok = snap::snap_to(hwnd, z);
            let wr1 = snap::window_rect(hwnd);
            let vr1 = snap::visible_rect(hwnd);
            out!("[snap] ok={ok} after wr={wr1:?} vr={vr1:?}");
        } else {
            out!("[snap] no zone {zi}");
        }
        return;
    }

    if args.iter().any(|a| a == "--update-check") {
        match update::check_once() {
            Ok(Some(info)) => out!("[update] available v{} zip={}", info.version, info.zip_url),
            Ok(None) => out!("[update] up-to-date v{}", env!("CARGO_PKG_VERSION")),
            Err(e) => out!("[update] check failed: {e}"),
        }
        return;
    }
    if let Some(pos) = args.iter().position(|a| a == "--update-apply") {
        // 测试用：--update-apply <zip_url> <version>
        let url = args.get(pos + 1).cloned().unwrap_or_default();
        let ver = args.get(pos + 2).cloned().unwrap_or_default();
        if url.is_empty() || ver.is_empty() {
            out!("[update] usage: --update-apply <zip_url> <version>");
            return;
        }
        match update::apply(&update::UpdateInfo { version: ver, zip_url: url }) {
            Ok(()) => out!("[update] apply started"),
            Err(e) => out!("[update] apply failed: {e}"),
        }
        return;
    }

    if args.iter().any(|a| a == "--gpu-probe") {
        #[cfg(feature = "gpu")]
        {
            match gpu::probe() {
                Some(info) => out!("[gpu] OK {info}"),
                None => out!("[gpu] unavailable, fallback to cpu"),
            }
        }
        #[cfg(not(feature = "gpu"))]
        {
            out!("[gpu] this binary was built without --features gpu");
        }
        return;
    }
    if let Some(pos) = args.iter().position(|a| a == "--selftest") {
        let secs: u64 = args.get(pos + 1).and_then(|v| v.parse().ok()).unwrap_or(4);
        let mons = zones::monitors();
        out!("[selftest] monitors={}", mons.len());
        let Some(mon) = mons.first().cloned() else {
            out!("[selftest] no monitor");
            return;
        };
        out!(
            "[selftest] {} full=({},{},{},{}) work=({},{},{},{}) dpi={} scale={:.2}",
            mon.device, mon.full.l, mon.full.t, mon.full.r, mon.full.b,
            mon.work.l, mon.work.t, mon.work.r, mon.work.b, mon.dpi, mon.scale()
        );
        let zs = zones::zones_px(cfg.zones_for(&mon.device), mon.work, cfg.canvas.gap, cfg.canvas.overlap_px);
        for (i, z) in zs.iter().enumerate() {
            out!("[selftest] zone {} = ({},{},{},{})", i + 1, z.l, z.t, z.r, z.b);
        }
        let Some(mut canvas) = Canvas::new(&cfg) else {
            out!("[selftest] canvas create FAILED");
            return;
        };
        out!("[selftest] font_loaded={} badge_show={}", canvas.font_loaded(), cfg.badge.show);
        let t0 = std::time::Instant::now();
        canvas.warm(mon.work, &zs, &cfg, mon.scale());
        out!("[selftest] warm = {:?}", t0.elapsed());
        if let Some(pos) = args.iter().position(|a| a == "--dump") {
            if let Some(path) = args.get(pos + 1) {
                let ok = canvas.dump_base_png(path);
                out!("[selftest] dump {path} ok={ok}");
            }
        }
        let t1 = std::time::Instant::now();
        canvas.show(mon.work, &zs, Some(zs.len().saturating_sub(1)), &cfg, mon.scale());
        out!("[selftest] first show = {:?}", t1.elapsed());
        let t2 = std::time::Instant::now();
        canvas.show(mon.work, &zs, Some(0), &cfg, mon.scale());
        out!("[selftest] hit switch = {:?}", t2.elapsed());
        out!("[selftest] badge_draw_calls={}", canvas::badge_calls());
        std::thread::sleep(std::time::Duration::from_secs(secs));
        canvas.hide();
        out!("[selftest] done (canvas hidden)");
        return;
    }

    if args.iter().any(|a| a == "--check") {
        let mons = zones::monitors();
        out!("monitors: {}", mons.len());
        for m in &mons {
            out!(
                "  {} work=({},{},{},{}) full=({},{},{},{}) dpi={} scale={:.2}",
                m.device, m.work.l, m.work.t, m.work.r, m.work.b,
                m.full.l, m.full.t, m.full.r, m.full.b, m.dpi, m.scale()
            );
            let layout = cfg.zones_for(&m.device);
            let zs = zones::zones_px(layout, m.work, cfg.canvas.gap, cfg.canvas.overlap_px);
            for (i, z) in zs.iter().enumerate() {
                out!(
                    "    zone {} {} rect=({},{},{},{}) {}x{}",
                    i + 1,
                    layout.get(i).map(|c| c.name.as_str()).unwrap_or(""),
                    z.l, z.t, z.r, z.b, z.w(), z.h()
                );
            }
        }
        out!("trigger={} overlap={} gap={} renderer={}",
            cfg.trigger.key, cfg.canvas.overlap_px, cfg.canvas.gap, cfg.renderer.backend);
        return;
    }

    // 单实例：DSH 退出会带走它启动的进程树，计划任务每分钟尝试拉起；
    // 已有实例在跑时这里直接退出，保证不会装两份钩子。
    // 单实例：已有实例在跑时默认退出；同目录存在 zonekit.takeover 标记（升级替换）时，
    // 结束旧实例、释放互斥量后接管。注意：busy 时 CreateMutexW 返回的是「打开已有对象」的句柄，
    // 必须先 CloseHandle 再重试，否则对象一直被我们自己的句柄撑着，永远显示 busy。
    {
        let name = win::wide("Local\\zonekit_single_instance");
        let m = unsafe { win::CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        let busy = m != 0 && unsafe { win::GetLastError() } == 183;
        if m == 0 {
            out!("[zonekit] CreateMutexW failed");
        }
        if busy {
            unsafe { win::CloseHandle(m) };
            let marker = config_path().with_file_name("zonekit.takeover");
            if !marker.exists() {
                out!("[zonekit] another instance is running, exit");
                return;
            }
            out!("[zonekit] takeover marker found -> terminating old instance(s)");
            kill_other_instances();
            let mut taken = false;
            for _ in 0..50 {
                let probe = unsafe { win::CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
                let still = probe != 0 && unsafe { win::GetLastError() } == 183;
                if probe != 0 && !still {
                    // 成功持有：故意不关闭句柄，让互斥对象随本进程存活
                    taken = true;
                    break;
                }
                if probe != 0 {
                    unsafe { win::CloseHandle(probe) };
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            let _ = std::fs::remove_file(&marker);
            if !taken {
                out!("[zonekit] takeover failed: old instance still running");
                return;
            }
            out!("[zonekit] takeover ok");
        }
    }

    let mut app_state = App {
        trigger: cfg.trigger.trigger(),
        cfg,
        canvas: None,
        monitors: Vec::new(),
        work: None,
        cur_dev: None,
        zones: Vec::new(),
        self_pid: std::process::id(),
        pressed: false,
        dragging: false,
        hwnd: 0,
        rect0: None,
        armed_at: None,
        last_trigger_seen: None,
        trig_prev: false,
        trig_disarmed: false,
        trig_prev_any: false,
        rmb_prev: false,
        hit: None,
        pause_until: None,
        preview_until: None,
        last_beat: Instant::now(),
        reload_at: None,
        session_probe: Instant::now(),
        mon_probe: Instant::now(),
        mon_sig: 0,
        inactive_hits: 0,
    };
    app_state.refresh_layout();
    app_state.mon_sig = monitors_sig(&app_state.monitors);
    let _ = APP.set(Mutex::new(app_state));
    if let Ok(mut a) = app().try_lock() {
        a.warm();
    }

    settings::start();
    // 自动更新：启动后检查 GitHub 最新 Release（[update] enabled = true 时）
    update::spawn();

    // 钩子跑在独立线程：主线程 tick / 画布再忙也不会拖慢输入
    std::thread::spawn(|| unsafe {
        let hinst = win::GetModuleHandleW(std::ptr::null());
        let m_hook = win::SetWindowsHookExW(win::WH_MOUSE_LL, Some(mouse_proc), hinst, 0);
        let k_hook = win::SetWindowsHookExW(win::WH_KEYBOARD_LL, Some(keyboard_proc), hinst, 0);
        logln(&format!("[zonekit] hooks mouse={m_hook} kbd={k_hook} (hook thread)"));
        if m_hook == 0 || k_hook == 0 {
            logln("[zonekit] hook install FAILED");
        }
        let mut msg = win::MSG {
            hwnd: 0, message: 0, wParam: 0, lParam: 0, time: 0,
            pt: win::POINT { x: 0, y: 0 }, lPrivate: 0,
        };
        while win::GetMessageW(&mut msg, 0, 0, 0) > 0 {
            win::TranslateMessage(&msg);
            win::DispatchMessageW(&msg);
        }
    });

    unsafe {
        let hinst = win::GetModuleHandleW(std::ptr::null());

        let cls = win::wide(MSG_CLASS);
        let wc = win::WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(msg_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: 0,
            hCursor: 0,
            hbrBackground: 0,
            lpszMenuName: std::ptr::null(),
            lpszClassName: cls.as_ptr(),
        };
        win::RegisterClassW(&wc);
        // 注册 explorer 的 "TaskbarCreated" 广播消息：explorer 重启/任务栏重建后用它补回托盘图标
        let tb_name = win::wide("TaskbarCreated");
        WM_TASKBARCREATED.store(win::RegisterWindowMessageW(tb_name.as_ptr()), Ordering::Relaxed);
        let title = win::wide("zonekit-msg");
        // 必须是**顶层窗口**才能收到 WM_DISPLAYCHANGE 广播（message-only 窗口收不到）。
        // 用 WS_POPUP + TOOLWINDOW 且从不 ShowWindow：不可见、不进任务栏，但能收广播。
        let hwnd = win::CreateWindowExW(
            win::WS_EX_TOOLWINDOW as win::DWORD,
            cls.as_ptr(),
            title.as_ptr(),
            win::WS_POPUP,
            0,
            0,
            0,
            0,
            0,
            0,
            hinst,
            std::ptr::null_mut(),
        );
        if hwnd == 0 {
            out!("[zonekit] message window failed");
            return;
        }
        tray_add(hwnd);
        out!("[zonekit] running");

        let mut msg = win::MSG {
            hwnd: 0,
            message: 0,
            wParam: 0,
            lParam: 0,
            time: 0,
            pt: win::POINT { x: 0, y: 0 },
            lPrivate: 0,
        };
        logln(&format!("[zonekit] msg size={} (expect 48)", std::mem::size_of::<win::MSG>()));
        // 不用 SetTimer/WM_TIMER（message-only 窗口收不到），直接 Peek + 固定节拍
        loop {
            while win::PeekMessageW(&mut msg, 0, 0, 0, win::PM_REMOVE) != 0 {
                if msg.message == win::WM_QUIT {
                    logln("[zonekit] exit (WM_QUIT)");
                    tray_remove(hwnd);
                    return;
                }
                win::TranslateMessage(&msg);
                win::DispatchMessageW(&msg);
            }
            // 开机时 explorer 通知区可能还没就绪：托盘没加上就每 500ms 重试
            tray_tick(hwnd);
            if let Ok(mut a) = app().try_lock() {
                a.tick();
            }
            // 等消息或 16ms：既省 CPU，又不会把输入攒起来
            win::MsgWaitForMultipleObjectsEx(0, std::ptr::null(), TICK_MS, 0x04FF, 0);
            let _ = &msg;
        }
    }
}
