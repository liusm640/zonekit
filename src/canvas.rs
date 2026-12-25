//! 画布：WS_EX_LAYERED 窗口 + tiny-skia 渲染 + 底图/命中块缓存。
//!
//! 性能要点（Python 版踩过的坑这里直接避开）：
//!   * 底图只在布局/分辨率变化时重画一次；
//!   * 命中切换只把「旧块恢复 + 新块覆盖」写进 DIB，单次 <2ms；
//!   * 上屏用 UpdateLayeredWindow，整块 19MB 但只传一次；
//!   * 60ms 去抖，鼠标在边界抖动时不连续上屏。

use std::collections::HashMap;
use std::time::Instant;

use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Rect as SkRect, Stroke, Transform};

use crate::config::{Config, Rgba};
use crate::win;
use crate::zones::Rect;

const CLASS_NAME: &str = "ZoneKitCanvasWnd";

pub static mut BADGE_CALLS: u32 = 0;
pub fn badge_calls() -> u32 {
    unsafe { BADGE_CALLS }
}

#[derive(Clone)]
struct Tile {
    x: i32,
    y: i32,
    pm: Pixmap,
}

unsafe impl Send for Canvas {}

pub struct Canvas {
    hwnd: win::HWND,
    memdc: win::HDC,
    hbmp: win::HBITMAP,
    bits: *mut u8,
    w: i32,
    h: i32,
    base: Option<(Rect, Vec<Rect>, Pixmap)>,
    tiles: HashMap<usize, Tile>,
    tile_order: Vec<usize>,
    visible: bool,
    painted: Option<usize>,
    painted_rect: Option<(i32, i32, i32, i32)>,
    need_full: bool,
    last_hit: Option<usize>,
    last_blit: Option<Instant>,
    toast: Option<String>,
    toast_until: Option<Instant>,
    font: Option<fontdue::Font>,
    scale: f64,
    #[cfg(feature = "gpu")]
    gpu: Option<crate::gpu::Gpu>,
    #[cfg(feature = "gpu")]
    gpu_failed: bool,
}

impl Canvas {
    pub fn new(cfg: &Config) -> Option<Self> {
        unsafe {
            let hinst = win::GetModuleHandleW(std::ptr::null());
            let cls = win::wide(CLASS_NAME);
            let wc = win::WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(wndproc),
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
            let title = win::wide("zonekit");
            let ex_style = (win::WS_EX_LAYERED
                | win::WS_EX_TRANSPARENT
                | win::WS_EX_NOACTIVATE
                | win::WS_EX_TOOLWINDOW
                | win::WS_EX_TOPMOST) as win::DWORD;
            let hwnd = win::CreateWindowExW(
                ex_style,
                cls.as_ptr(),
                title.as_ptr(),
                win::WS_POPUP,
                0,
                0,
                1,
                1,
                0,
                0,
                hinst,
                std::ptr::null_mut(),
            );
            if hwnd == 0 {
                return None;
            }
            let font = load_font(&cfg.badge.font_path);
            Some(Self {
                hwnd,
                memdc: 0,
                hbmp: 0,
                bits: std::ptr::null_mut(),
                w: 0,
                h: 0,
                base: None,
                tiles: HashMap::new(),
                tile_order: Vec::new(),
                visible: false,
                painted: None,
                painted_rect: None,
                need_full: true,
                last_hit: None,
                last_blit: None,
                toast: None,
                toast_until: None,
                font,
                scale: 1.0,
                #[cfg(feature = "gpu")]
                gpu: None,
                #[cfg(feature = "gpu")]
                gpu_failed: false,
            })
        }
    }

    #[inline]
    pub fn font_loaded(&self) -> bool {
        self.font.is_some()
    }

    /// 诊断用：把当前底图存成 PNG（CPU/GPU 路径都能用）
    pub fn dump_base_png(&self, path: &str) -> bool {
        match self.base.as_ref() {
            Some((_, _, pm)) => pm.save_png(path).is_ok(),
            None => false,
        }
    }

    pub fn hwnd(&self) -> win::HWND {
        self.hwnd
    }

    pub fn invalidate(&mut self) {
        self.base = None;
        self.tiles.clear();
        self.need_full = true;
    }

    // ---------------- 表面 ----------------

    fn ensure_surface(&mut self, w: i32, h: i32) {
        if self.w == w && self.h == h && !self.bits.is_null() {
            return;
        }
        unsafe {
            if !self.bits.is_null() {
                win::DeleteObject(self.hbmp);
                win::DeleteDC(self.memdc);
                self.bits = std::ptr::null_mut();
            }
            let screen = win::GetDC(0);
            let memdc = win::CreateCompatibleDC(screen);
            let mut bmi = win::BITMAPINFO::default();
            bmi.bmiHeader.biWidth = w;
            bmi.bmiHeader.biHeight = -h;
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let hbmp = win::CreateDIBSection(
                memdc,
                &bmi,
                win::DIB_RGB_COLORS,
                &mut bits,
                0,
                0,
            );
            win::SelectObject(memdc, hbmp);
            win::ReleaseDC(0, screen);
            self.memdc = memdc;
            self.hbmp = hbmp;
            self.bits = bits as *mut u8;
            self.w = w;
            self.h = h;
            self.need_full = true;
        }
    }

    fn blit(&self, work: Rect) {
        unsafe {
            let screen = win::GetDC(0);
            let dst = win::POINT { x: work.l, y: work.t };
            let size = win::SIZE { cx: work.w(), cy: work.h() };
            let src = win::POINT { x: 0, y: 0 };
            let blend = win::BLENDFUNCTION {
                BlendOp: win::AC_SRC_OVER,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: win::AC_SRC_ALPHA,
            };
            win::UpdateLayeredWindow(
                self.hwnd,
                screen,
                &dst,
                &size,
                self.memdc,
                &src,
                0,
                &blend,
                win::ULW_ALPHA,
            );
            win::ReleaseDC(0, screen);
        }
    }

    // ---------------- 渲染 ----------------

    /// GPU 路径：Direct2D 把分区形状画进 DIB → 读回 Pixmap（BGRA→RGBA）→ 叠字徽章。
    /// 返回 None 表示放弃/失败（调用方回退 CPU）。
    #[cfg(feature = "gpu")]
    fn build_base_gpu(&mut self, work: Rect, zones: &[Rect], cfg: &Config) -> Option<bool> {
        let w = work.w().max(1);
        let h = work.h().max(1);
        self.ensure_surface(w, h);
        if self.bits.is_null() {
            return Some(false);
        }
        if self.gpu_failed {
            return Some(false);
        }
        if self.gpu.is_none() {
            match crate::gpu::Gpu::new() {
                Some(g) => self.gpu = Some(g),
                None => {
                    self.gpu_failed = true;
                    return Some(false);
                }
            }
        }
        let ok = match self.gpu.as_ref() {
            Some(g) => g.render_base(self.memdc, w, h, work, zones, cfg),
            None => false,
        };
        if !ok {
            self.gpu_failed = true;
            self.gpu = None;
            return Some(false);
        }
        let mut pm = Pixmap::new(w as u32, h as u32)?;
        unsafe {
            let src = std::slice::from_raw_parts(self.bits, (w * h * 4) as usize);
            let dst = pm.data_mut();
            for i in (0..src.len()).step_by(4) {
                dst[i] = src[i + 2];
                dst[i + 1] = src[i + 1];
                dst[i + 2] = src[i];
                dst[i + 3] = src[i + 3];
            }
        }
        if cfg.badge.show {
            if let Some(font) = self.font.as_ref() {
                for (i, z) in zones.iter().enumerate() {
                    draw_badge(&mut pm, *z, work, cfg, font, i + 1, false, self.scale);
                }
            }
        }
        self.base = Some((work, zones.to_vec(), pm));
        self.tiles.clear();
        self.tile_order.clear();
        self.need_full = true;
        crate::logln(&format!("[canvas] base rendered by Direct2D (gpu) {}x{}", w, h));
        Some(true)
    }

    fn build_base(&mut self, work: Rect, zones: &[Rect], cfg: &Config) {
        let w = work.w().max(1);
        let h = work.h().max(1);
        #[cfg(feature = "gpu")]
        if cfg.renderer.backend.eq_ignore_ascii_case("gpu") && !cfg.canvas.shadow.enabled {
            if let Some(true) = self.build_base_gpu(work, zones, cfg) {
                return;
            }
            crate::logln("[canvas] gpu base unavailable, fallback to cpu");
        }
        let Some(mut pm) = Pixmap::new(w as u32, h as u32) else {
            crate::logln("canvas: base pixmap alloc failed");
            return;
        };
        // 全透明：Pixmap::new 已是全 0，无需 fill

        for (i, z) in zones.iter().enumerate() {
            draw_zone(&mut pm, *z, work, cfg, false, None);
            if cfg.badge.show {
                if let Some(font) = self.font.as_ref() {
                    draw_badge(&mut pm, *z, work, cfg, font, i + 1, false, self.scale);
                }
            }
        }
        self.base = Some((work, zones.to_vec(), pm));
        self.tiles.clear();
        self.tile_order.clear();
        self.need_full = true;
    }

    fn build_tile(&mut self, idx: usize, work: Rect, zones: &[Rect], cfg: &Config) {
        let Some((_, _, base)) = self.base.as_ref() else { return };
        let Some(zone) = zones.get(idx).copied() else { return };
        let x = zone.l - work.l;
        let y = zone.t - work.t;
        let w = zone.w().max(1);
        let h = zone.h().max(1);
        // 复制底图该区域
        let Some(mut pm) = Pixmap::new(w as u32, h as u32) else { return };
        {
            let bw = base.width() as i32;
            let dest = pm.data_mut();
            let src = base.data();
            for row in 0..h {
                let sy = y + row;
                if sy < 0 || sy >= base.height() as i32 {
                    continue;
                }
                let sx = x.max(0);
                let ex = (x + w).min(bw);
                if ex <= sx {
                    continue;
                }
                let src_off = ((sy * bw + sx) * 4) as usize;
                let dst_off = ((row * w + (sx - x)) * 4) as usize;
                let len = ((ex - sx) * 4) as usize;
                dest[dst_off..dst_off + len].copy_from_slice(&src[src_off..src_off + len]);
            }
        }
        // 在副本上重画命中态
        let local = Rect { l: 0, t: 0, r: w, b: h };
        draw_zone(&mut pm, local, Rect { l: 0, t: 0, r: w, b: h }, cfg, true, Some((x, y)));
        if cfg.badge.show {
            if let Some(font) = self.font.as_ref() {
                draw_badge(&mut pm, local, Rect { l: 0, t: 0, r: w, b: h }, cfg, font, idx + 1, true, self.scale);
            }
        }
        // FIFO 上限 2：7 个分区全缓存会把常驻内存推高到 150MB+
        const TILE_CAP: usize = 2;
        if !self.tiles.contains_key(&idx) {
            self.tile_order.push(idx);
            while self.tile_order.len() > TILE_CAP {
                let old = self.tile_order.remove(0);
                self.tiles.remove(&old);
            }
        }
        self.tiles.insert(idx, Tile { x, y, pm });
    }

    fn restore_rect(&mut self, rect: (i32, i32, i32, i32)) {
        if self.bits.is_null() || self.w <= 0 || self.h <= 0 {
            return;
        }
        let Some((work, _, base)) = self.base.as_ref() else { return };
        let (x, y, w, h) = rect;
        let bw = base.width() as i32;
        let bh = base.height() as i32;
        let total = (self.w as usize) * (self.h as usize) * 4;
        let dest = unsafe { std::slice::from_raw_parts_mut(self.bits, total) };
        let bdata = base.data();
        for row in 0..h {
            let sy = y + row;
            if sy < 0 || sy >= bh {
                continue;
            }
            let dy = y + row;
            if dy < 0 || dy >= self.h {
                continue;
            }
            let sx = x.max(0);
            let ex = (x + w).min(bw);
            if ex <= sx {
                continue;
            }
            let s_off = ((sy * bw + sx) * 4) as usize;
            let d_off = ((dy * self.w + sx) * 4) as usize;
            let len = ((ex - sx) * 4) as usize;
            if d_off + len > total || s_off + len > bdata.len() {
                break;
            }
            copy_bgra(&mut dest[d_off..d_off + len], &bdata[s_off..s_off + len]);
        }
        let _ = work;
    }

    fn paint_tile(&mut self, idx: usize) {
        if self.bits.is_null() || self.w <= 0 || self.h <= 0 {
            return;
        }
        let Some(tile) = self.tiles.get(&idx) else { return };
        let (x, y, w, h) = (tile.x, tile.y, tile.pm.width() as i32, tile.pm.height() as i32);
        let data = tile.pm.data();
        let dest = unsafe { std::slice::from_raw_parts_mut(self.bits, (self.w * self.h * 4) as usize) };
        for row in 0..h {
            let dy = y + row;
            if dy < 0 || dy >= self.h {
                continue;
            }
            let sx = x.max(0);
            let ex = (x + w).min(self.w);
            if ex <= sx {
                continue;
            }
            let s_off = ((row * w + (sx - x)) * 4) as usize;
            let d_off = ((dy * self.w + sx) * 4) as usize;
            let len = ((ex - sx) * 4) as usize;
            copy_bgra(&mut dest[d_off..d_off + len], &data[s_off..s_off + len]);
        }
    }

    fn paint_full(&mut self) {
        if self.bits.is_null() || self.w <= 0 || self.h <= 0 {
            return;
        }
        let Some((_, _, base)) = self.base.as_ref() else { return };
        let total = (self.w as usize) * (self.h as usize) * 4;
        let dest = unsafe { std::slice::from_raw_parts_mut(self.bits, total) };
        let src = base.data();
        let w = self.w as usize;
        let h = (self.h as usize).min(base.height() as usize);
        let bw = base.width() as usize;
        for row in 0..h {
            let d_off = row * w * 4;
            let s_off = row * bw * 4;
            let len = w.min(bw) * 4;
            if d_off + len > total || s_off + len > src.len() {
                break;
            }
            copy_bgra(&mut dest[d_off..d_off + len], &src[s_off..s_off + len]);
        }
    }

    /// 上屏：work/zones 不变则复用底图，只处理命中块。
    pub fn show(&mut self, work: Rect, zones: &[Rect], hit: Option<usize>, cfg: &Config, scale: f64) {
        let mut raised = false;
        self.scale = scale.clamp(0.75, 3.0);
        if work.w() <= 0 || work.h() <= 0 {
            self.hide();
            return;
        }
        let stale = match self.base.as_ref() {
            Some((w0, z0, _)) => !w0.same(&work) || z0.len() != zones.len()
                || z0.iter().zip(zones.iter()).any(|(a, b)| !a.same(b)),
            None => true,
        };
        if stale {
            self.build_base(work, zones, cfg);
        }
        let debounce = cfg.behavior.redraw_debounce_ms as f64 / 1000.0;
        if !stale && hit == self.painted && self.visible {
            return;
        }
        if !stale {
            if let (Some(last), Some(prev)) = (self.last_blit, self.painted) {
                if hit != self.painted && last.elapsed().as_secs_f64() < debounce {
                    return; // 去抖：等下一拍
                }
                let _ = prev;
            }
        }
        self.ensure_surface(work.w(), work.h());

        if self.need_full {
            self.paint_full();
            self.need_full = false;
            self.painted = None;
            self.painted_rect = None;
        }
        if hit != self.painted {
            if let Some(prev) = self.painted_rect.take() {
                self.restore_rect(prev);
            }
            if let Some(idx) = hit {
                if !self.tiles.contains_key(&idx) {
                    self.build_tile(idx, work, zones, cfg);
                }
                if let Some(tile) = self.tiles.get(&idx) {
                    self.painted_rect =
                        Some((tile.x, tile.y, tile.pm.width() as i32, tile.pm.height() as i32));
                }
                self.paint_tile(idx);
            }
            self.painted = hit;
        }
        if !self.visible {
            unsafe {
                win::ShowWindow(self.hwnd, win::SW_SHOWNA);
            }
            self.visible = true;
        }
        self.blit(work);
        if !raised {
            // 画布要盖在任务栏之上：置顶层顶部（只移动 z-order，不改位置/尺寸/激活状态）
            unsafe {
                win::SetWindowPos(
                    self.hwnd,
                    win::HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    win::SWP_NOMOVE | win::SWP_NOSIZE | win::SWP_NOACTIVATE,
                );
            }
            raised = true;
        }
        self.last_hit = hit;
        self.last_blit = Some(Instant::now());
    }

    pub fn hide(&mut self) {
        if self.visible {
            unsafe {
                win::ShowWindow(self.hwnd, win::SW_HIDE);
            }
            self.visible = false;
        }
        self.painted = None;
        self.painted_rect = None;
        self.last_hit = None;
        // 关键：隐藏后 DIB 里还留着上一次的绿色块，下次 show 必须先整张重铺底图，
        // 否则 painted=None 跳过了 restore，旧绿块会和新绿块一起显示。
        self.need_full = true;
    }

    pub fn set_toast(&mut self, text: &str, ms: u64) {
        self.toast = Some(text.to_string());
        self.toast_until = Some(Instant::now() + std::time::Duration::from_millis(ms));
    }

    pub fn toast_active(&self) -> bool {
        self.toast_until.map_or(false, |t| Instant::now() < t)
    }
}

// ---------------- 绘制原语 ----------------


/// tiny-skia 0.11 的 PathBuilder 没有 push_round_rect：自己用三次贝塞尔拼。
/// tiny-skia 出的是 RGBA，UpdateLayeredWindow 要 BGRA —— 逐像素交换 R/B。
#[inline]
fn copy_bgra(dst: &mut [u8], src: &[u8]) {
    for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
        d[0] = s[2];
        d[1] = s[1];
        d[2] = s[0];
        d[3] = s[3];
    }
}

fn round_rect(pb: &mut PathBuilder, r: SkRect, rad: f32) {
    if rad <= 0.5 {
        pb.push_rect(r);
        return;
    }
    let (l, t, rr, b) = (r.left(), r.top(), r.right(), r.bottom());
    let rad = rad.min((rr - l) / 2.0).min((b - t) / 2.0).max(0.0);
    if rad <= 0.5 {
        pb.push_rect(r);
        return;
    }
    let k = 0.552_284_8 * rad;
    pb.move_to(l + rad, t);
    pb.line_to(rr - rad, t);
    pb.cubic_to(rr - rad + k, t, rr, t + rad - k, rr, t + rad);
    pb.line_to(rr, b - rad);
    pb.cubic_to(rr, b - rad + k, rr - rad + k, b, rr - rad, b);
    pb.line_to(l + rad, b);
    pb.cubic_to(l + rad - k, b, l, b - rad + k, l, b - rad);
    pb.line_to(l, t + rad);
    pb.cubic_to(l, t + rad - k, l + rad - k, t, l + rad, t);
    pb.close();
}


fn scale_rect(z: Rect, work: Rect) -> SkRect {
    SkRect::from_ltrb(
        (z.l - work.l) as f32,
        (z.t - work.t) as f32,
        (z.r - work.l) as f32,
        (z.b - work.t) as f32,
    )
    .unwrap_or(SkRect::from_ltrb(0.0, 0.0, 1.0, 1.0).unwrap())
}

fn draw_zone(
    pm: &mut Pixmap,
    z: Rect,
    work: Rect,
    cfg: &Config,
    active: bool,
    _origin: Option<(i32, i32)>,
) {
    let r = scale_rect(z, work);
    let radius = cfg.canvas.radius as f32;

    // 阴影（多层外扩模拟柔和；GPU 后端会替换成真模糊）
    if cfg.canvas.shadow.enabled {
        let sc = Rgba::parse(&cfg.canvas.shadow.color, Rgba::new(0, 0, 0, 80));
        let layers = 3u32;
        let blur = cfg.canvas.shadow.blur.max(1.0) as f32;
        for i in 0..layers {
            let grow = (i as f32 + 1.0) * (blur / layers as f32);
            let a = (sc.a as f32 / 255.0) * (0.45 / layers as f32);
            let mut paint = Paint::default();
            paint.set_color(Color::from_rgba8(
                sc.r,
                sc.g,
                sc.b,
                (a * 255.0).clamp(0.0, 255.0) as u8,
            ));
            paint.anti_alias = true;
            let off = match SkRect::from_ltrb(
                r.left() + cfg.canvas.shadow.offset_x as f32 - grow,
                r.top() + cfg.canvas.shadow.offset_y as f32 - grow,
                r.right() + cfg.canvas.shadow.offset_x as f32 + grow,
                r.bottom() + cfg.canvas.shadow.offset_y as f32 + grow,
            ) {
                Some(v) => v,
                None => continue,
            };
            let mut p2 = PathBuilder::new();
            round_rect(&mut p2, off, radius);
            if let Some(path2) = p2.finish() {
                pm.fill_path(&path2, &paint, FillRule::Winding, Transform::identity(), None);
            }
        }
    }

    let mut pb = PathBuilder::new();
    round_rect(&mut pb, r, radius);
    let Some(path) = pb.finish() else { return };

    // 填充
    let (fill_hex, fill_a) = if active {
        (&cfg.canvas.active_fill_color, cfg.canvas.active_opacity)
    } else {
        (&cfg.canvas.fill_color, cfg.canvas.opacity)
    };
    if fill_a > 0.001 {
        let c = Rgba::parse(fill_hex, Rgba::new(59, 130, 246, 255));
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(c.r, c.g, c.b, (fill_a * 255.0) as u8));
        paint.anti_alias = true;
        pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }

    // 边框：向内收半个线宽，避免 1px 线被裁一半
    let (border_hex, border_w) = if active {
        (&cfg.canvas.active_border_color, cfg.canvas.active_border_width)
    } else {
        (&cfg.canvas.border_color, cfg.canvas.border_width)
    };
    if border_w > 0.0 {
        let c = Rgba::parse(border_hex, Rgba::new(255, 255, 255, 255));
        let mut paint = Paint::default();
        paint.set_color(c.color());
        paint.anti_alias = true;
        let half = border_w as f32 / 2.0;
        let inner = match SkRect::from_ltrb(
            r.left() + half,
            r.top() + half,
            r.right() - half,
            r.bottom() - half,
        ) {
            Some(v) => v,
            None => r,
        };
        let mut pb2 = PathBuilder::new();
        round_rect(&mut pb2, inner, radius);
        if let Some(p2) = pb2.finish() {
            let stroke = Stroke { width: border_w as f32, ..Default::default() };
            pm.stroke_path(&p2, &paint, &stroke, Transform::identity(), None);
        }
    }
}

fn draw_badge(
    pm: &mut Pixmap,
    z: Rect,
    work: Rect,
    cfg: &Config,
    font: &fontdue::Font,
    index: usize,
    active: bool,
    cfg_scale: f64,
) {
    let size = cfg.badge.size * cfg_scale;
    let d = size.round().max(8.0) as u32;
    let Some(mut badge) = Pixmap::new(d, d) else { return };
    unsafe { BADGE_CALLS += 1; }
    let radius = d as f32 / 2.0;
    let color = Rgba::parse(
        if active { &cfg.badge.active_background } else { &cfg.badge.background },
        Rgba::new(59, 130, 246, 255),
    );
    let mut paint = Paint::default();
    paint.set_color(color.color());
    paint.anti_alias = true;
    let mut pb = PathBuilder::new();
    pb.push_circle(radius, radius, radius - 0.5);
    if let Some(path) = pb.finish() {
        badge.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }

    // 文字：fontdue 光栅化后按墨迹盒精确居中
    let text = index.to_string();
    let px = (if active { cfg.badge.active_font_size } else { cfg.badge.font_size } as f64 * cfg_scale) as f32;
    let tc = Rgba::parse(&cfg.badge.text_color, Rgba::new(255, 255, 255, 255));
    let mut glyphs: Vec<(u32, u32, i32, i32, Vec<u8>)> = Vec::new(); // w,h,xmin,ymin,alpha
    let mut total_w = 0i32;
    let mut max_h = 0i32;
    for ch in text.chars() {
        let (m, bitmap) = font.rasterize(ch, px);
        total_w += m.advance_width as i32;
        max_h = max_h.max(m.height as i32);
        glyphs.push((m.width as u32, m.height as u32, m.xmin, m.ymin, bitmap));
    }
    // 用实际墨迹宽度重算居中
    let ink_w: i32 = glyphs.iter().map(|g| g.0 as i32).sum();
    let ink_h: i32 = glyphs.iter().map(|g| g.1 as i32).max().unwrap_or(0);
    let _ = (total_w, max_h);
    let start_x = (d as i32 - ink_w) / 2;
    let base_y = (d as i32 - ink_h) / 2;
    let mut cursor = start_x;
    let data = badge.data_mut();
    for (gw, gh, _xmin, _ymin, bitmap) in glyphs {
        for gy in 0..gh {
            for gx in 0..gw {
                let a = bitmap[(gy * gw + gx) as usize];
                if a == 0 {
                    continue;
                }
                let px_x = cursor + gx as i32;
                let px_y = base_y + gy as i32;
                if px_x < 0 || px_y < 0 || px_x >= d as i32 || px_y >= d as i32 {
                    continue;
                }
                let off = ((px_y as u32 * d + px_x as u32) * 4) as usize;
                blend_pixel(&mut data[off..off + 4], tc, a);
            }
        }
        cursor += gw as i32 + 1; // 字间距 1px
    }

    // 合成到主画布中心
    let zone = scale_rect(z, work);
    let cx = (zone.left() + zone.right()) / 2.0;
    let cy = (zone.top() + zone.bottom()) / 2.0;
    let dst_x = (cx - radius) as i32;
    let dst_y = (cy - radius) as i32;
    let pw = pm.width() as i32;
    let ph = pm.height() as i32;
    let bd = badge.data();
    let pmw = pm.width() as i32;
    let out = pm.data_mut();
    for row in 0..d as i32 {
        let y = dst_y + row;
        if y < 0 || y >= ph {
            continue;
        }
        for col in 0..d as i32 {
            let x = dst_x + col;
            if x < 0 || x >= pw {
                continue;
            }
            let s_off = ((row as u32 * d + col as u32) * 4) as usize;
            let a = bd[s_off + 3];
            if a == 0 {
                continue;
            }
            let d_off = ((y * pmw + x) * 4) as usize;
            over_pixel(&mut out[d_off..d_off + 4], &bd[s_off..s_off + 4]);
        }
    }
}

#[inline]
fn blend_pixel(dst: &mut [u8], color: Rgba, alpha: u8) {
    let a = (alpha as u32 * color.a as u32) / 255;
    if a == 0 {
        return;
    }
    let inv = 255 - a;
    for i in 0..3 {
        let c = match i {
            0 => color.r,
            1 => color.g,
            _ => color.b,
        } as u32;
        dst[i] = ((c * a + dst[i] as u32 * inv) / 255) as u8;
    }
    dst[3] = (a + dst[3] as u32 * inv / 255) as u8;
}

/// premultiplied "over"（源已预乘）
#[inline]
fn over_pixel(dst: &mut [u8], src: &[u8]) {
    let sa = src[3] as u32;
    if sa == 255 {
        dst.copy_from_slice(src);
        return;
    }
    if sa == 0 {
        return;
    }
    let inv = 255 - sa;
    for i in 0..3 {
        dst[i] = (src[i] as u32 + dst[i] as u32 * inv / 255) as u8;
    }
    dst[3] = (sa + dst[3] as u32 * inv / 255) as u8;
}

fn load_font(path: &str) -> Option<fontdue::Font> {
    // 配置路径优先，缺失时按顺序回退到系统里一定有字重够的字体
    let candidates = [
        path,
        "C:/Windows/Fonts/JetBrainsMono-Bold.ttf",
        "C:/Windows/Fonts/seguisb.ttf",
        "C:/Windows/Fonts/segoeuib.ttf",
        "C:/Windows/Fonts/msyhbd.ttc",
        "C:/Windows/Fonts/arialbd.ttf",
        "C:/Windows/Fonts/consolab.ttf",
    ];
    for p in candidates {
        if let Ok(bytes) = std::fs::read(p) {
            if let Ok(font) = fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default()) {
                println!("[zonekit] font: {p}");
                return Some(font);
            }
        }
    }
    eprintln!("[zonekit] no usable font found; badges disabled");
    None
}

unsafe extern "system" fn wndproc(hwnd: win::HWND, msg: win::UINT, wp: win::WPARAM, lp: win::LPARAM) -> win::LRESULT {
    match msg {
        win::WM_DESTROY => 0,
        _ => win::DefWindowProcW(hwnd, msg, wp, lp),
    }
}

impl Canvas {
    /// 预热：把底图画好但不显示（启动时调一次，避免第一次拖动付 100ms+）。
    pub fn warm(&mut self, work: Rect, zones: &[Rect], cfg: &Config, scale: f64) {
        self.scale = scale.clamp(0.75, 3.0);
        let stale = match self.base.as_ref() {
            Some((w0, z0, _)) => {
                !w0.same(&work)
                    || z0.len() != zones.len()
                    || z0.iter().zip(zones.iter()).any(|(a, b)| !a.same(b))
            }
            None => true,
        };
        if stale {
            self.build_base(work, zones, cfg);
        }
    }
}
