//! 自由画布：所有 zone 用 0..1 相对比例描述，落到任意分辨率的实际工作区。

use crate::config::ZoneCfg;
use crate::win::{self, MONITORINFOEXW, POINT, RECT};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}

impl Rect {
    pub fn from_win(r: RECT) -> Self {
        Self { l: r.left, t: r.top, r: r.right, b: r.bottom }
    }

    pub fn w(&self) -> i32 {
        (self.r - self.l).max(0)
    }

    pub fn h(&self) -> i32 {
        (self.b - self.t).max(0)
    }

    pub fn cx(&self) -> f64 {
        (self.l + self.r) as f64 / 2.0
    }

    pub fn cy(&self) -> f64 {
        (self.t + self.b) as f64 / 2.0
    }

    pub fn area(&self) -> i64 {
        self.w() as i64 * self.h() as i64
    }

    pub fn same(&self, other: &Rect) -> bool {
        self.l == other.l && self.t == other.t && self.r == other.r && self.b == other.b
    }
}

#[derive(Clone, Debug)]
pub struct Monitor {
    pub hmon: win::HMONITOR,
    pub work: Rect,
    /// 物理边界（含任务栏区域），判断全屏用
    pub full: Rect,
    pub device: String,
    /// 96 = 100%，120 = 125%，144 = 150%
    pub dpi: u32,
}

impl Monitor {
    pub fn scale(&self) -> f64 {
        (self.dpi as f64 / 96.0).clamp(0.75, 3.0)
    }
}

/// 枚举所有显示器的工作区（含 DPI）。
pub fn monitors() -> Vec<Monitor> {
    let mut out: Vec<Monitor> = Vec::new();
    unsafe extern "system" fn cb(
        hmon: win::HMONITOR,
        _hdc: win::HDC,
        _clip: *mut RECT,
        lparam: win::LPARAM,
    ) -> win::BOOL {
        let list = &mut *(lparam as *mut Vec<Monitor>);
        let mut info = MONITORINFOEXW::default();
        info.cbSize = std::mem::size_of::<MONITORINFOEXW>() as win::DWORD;
        if win::GetMonitorInfoW(hmon, &mut info) != 0 {
            let mut dx = 96u32;
            let mut dy = 96u32;
            let _ = win::get_dpi_for_monitor(hmon, 0, &mut dx, &mut dy);
            list.push(Monitor {
                hmon,
                work: Rect::from_win(info.rcWork),
                full: Rect::from_win(info.rcMonitor),
                device: win::from_wide(&info.szDevice),
                dpi: dx.max(96),
            });
        }
        1
    }
    let ptr = &mut out as *mut Vec<Monitor> as win::LPARAM;
    unsafe {
        win::EnumDisplayMonitors(0, std::ptr::null(), Some(cb), ptr);
    }
    out.sort_by_key(|m| m.work.l);
    out
}

/// 某个点落在哪台显示器上（用工作区中心距离兜底，不依赖 MonitorFromPoint 的空会话行为）。
pub fn monitor_at(ms: &[Monitor], x: i32, y: i32) -> Option<&Monitor> {
    let mut hmon = 0isize;
    unsafe {
        hmon = win::MonitorFromPoint(POINT { x, y }, win::MONITOR_DEFAULTTONEAREST);
    }
    if let Some(m) = ms.iter().find(|m| m.hmon == hmon) {
        return Some(m);
    }
    // 回退：包含该点的显示器物理范围，取面积最小者
    ms.iter()
        .filter(|m| x >= m.full.l && x < m.full.r && y >= m.full.t && y < m.full.b)
        .min_by_key(|m| m.full.area())
        .or_else(|| ms.first())
}

/// 相对比例 → 像素矩形（按 gap 内缩）。
pub fn zones_px(zones: &[ZoneCfg], work: Rect, gap: f64, overlap: f64) -> Vec<Rect> {
    let w = work.w() as f64;
    let h = work.h() as f64;
    let half = gap / 2.0;
    let grow = overlap.max(0.0).round() as i32;
    zones
        .iter()
        .map(|z| {
            let l = work.l as f64 + z.x * w + half;
            let t = work.t as f64 + z.y * h + half;
            let r = work.l as f64 + (z.x + z.w) * w - half;
            let b = work.t as f64 + (z.y + z.h) * h - half;
            Rect {
                l: l.round() as i32,
                t: t.round() as i32,
                // 向右下各扩 overlap 像素：相邻分区重叠 1px，窗口贴上去就看不到缝
                r: (r.round() as i32 + grow).min(work.r),
                b: (b.round() as i32 + grow).min(work.b),
            }
        })
        .collect()
}

/// 窗口是否全屏（覆盖整块显示器，且不是最大化那种还留着标题栏的情况用尺寸判定）。
pub fn is_fullscreen(hwnd: crate::win::HWND, win: Rect, mon: &Monitor) -> bool {
    let f = mon.full;
    let tol = 2;
    let covers = (win.l - f.l).abs() <= tol
        && (win.t - f.t).abs() <= tol
        && (win.r - f.r).abs() <= tol
        && (win.b - f.b).abs() <= tol;
    if !covers {
        return false;
    }
    // 有标题栏的窗口即使铺满屏幕也是"最大化"，不是全屏（最大化窗口要允许拖动）
    let style = unsafe { crate::win::GetWindowLongPtrW(hwnd, crate::win::GWL_STYLE) };
    const WS_CAPTION: isize = 0x00C0_0000;
    style & WS_CAPTION == 0
}

/// 鼠标到各 zone 中心的欧氏距离，取最小。
///
/// 「兜底分区」（面积 ≥ 总包围盒 `huge_ratio`，典型是 full 0..1）特殊处理：
/// 它的中心正好是屏幕正中，若按纯距离竞争会吸走所有中间拖动；但完全禁用又用不了。
/// 折中：只有鼠标离它中心足够近（`huge_center_radius` × 屏幕短边）时才允许它胜出。
pub fn pick_nearest(zones: &[Rect], x: i32, y: i32, huge_ratio: f64, huge_center_radius: f64) -> Option<usize> {
    let (px, py) = (x as f64, y as f64);
    let mut bounds: Option<Rect> = None;
    for z in zones {
        bounds = Some(match bounds {
            None => *z,
            Some(b) => Rect {
                l: b.l.min(z.l),
                t: b.t.min(z.t),
                r: b.r.max(z.r),
                b: b.b.max(z.b),
            },
        });
    }
    let (total, short) = match bounds {
        Some(b) => (b.area().max(1) as f64, b.w().min(b.h()).max(1) as f64),
        None => (1.0, 1.0),
    };
    let huge_radius = short * huge_center_radius.clamp(0.05, 1.0);

    let mut best: Option<(f64, usize)> = None;
    let mut best_huge: Option<(f64, usize)> = None;
    for (i, z) in zones.iter().enumerate() {
        let dx = px - z.cx();
        let dy = py - z.cy();
        let d = (dx * dx + dy * dy).sqrt();
        let huge = z.area() as f64 >= total * huge_ratio;
        if huge {
            if d <= huge_radius && best_huge.map_or(true, |(bd, _)| d < bd) {
                best_huge = Some((d, i));
            }
            continue;
        }
        if best.map_or(true, |(bd, _)| d < bd) {
            best = Some((d, i));
        }
    }
    // 兜底分区在"明显更近"（进入中心半径）时优先，否则用具体分区
    match (best_huge, best) {
        (Some((hd, hi)), Some((bd, _))) if hd <= bd * 1.2 => Some(hi),
        (Some((_, hi)), None) => Some(hi),
        (_, Some((_, bi))) => Some(bi),
        _ => zones
            .iter()
            .enumerate()
            .map(|(i, z)| {
                let dx = px - z.cx();
                let dy = py - z.cy();
                (dx * dx + dy * dy, i)
            })
            .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(_, i)| i),
    }
}

/// 某个矩形（窗口）最贴合哪个 zone：按可见面积重叠最大，其次中心距离。
pub fn pick_for_rect(zones: &[Rect], win: Rect) -> Option<usize> {
    let mut best: Option<(i64, f64, usize)> = None;
    for (i, z) in zones.iter().enumerate() {
        let ox = (win.r.min(z.r) - win.l.max(z.l)).max(0) as i64;
        let oy = (win.b.min(z.b) - win.t.max(z.t)).max(0) as i64;
        let overlap = ox * oy;
        let dx = win.cx() - z.cx();
        let dy = win.cy() - z.cy();
        let dist = (dx * dx + dy * dy).sqrt();
        let better = match best {
            None => true,
            Some((bo, bd, _)) => overlap > bo || (overlap == bo && dist < bd),
        };
        if better {
            best = Some((overlap, dist, i));
        }
    }
    best.map(|(_, _, i)| i)
}

/// Win+方向：在当前 zone 的基础上，找该方向上最近的 zone；没有则从另一侧绕回。
pub fn neighbor(zones: &[Rect], cur: usize, dx: i32, dy: i32) -> Option<usize> {
    if zones.len() < 2 || cur >= zones.len() {
        return None;
    }
    let c = zones[cur];
    let (cx, cy) = (c.cx(), c.cy());
    let mut forward: Option<(f64, usize)> = None;
    let mut backward: Option<(f64, usize)> = None;
    for (i, z) in zones.iter().enumerate() {
        if i == cur {
            continue;
        }
        let (zx, zy) = (z.cx(), z.cy());
        let (adx, ady) = (zx - cx, zy - cy);
        let along = if dx != 0 { adx * dx as f64 } else { ady * dy as f64 };
        if along.abs() < 4.0 {
            continue;
        }
        let perp = if dx != 0 { ady.abs() } else { adx.abs() };
        let cost = perp * 2.0 + along.abs();
        if along > 0.0 {
            if forward.map_or(true, |(c0, _)| cost < c0) {
                forward = Some((cost, i));
            }
        } else if backward.map_or(true, |(c0, _)| cost < c0) {
            backward = Some((cost, i));
        }
    }
    forward.or(backward).map(|(_, i)| i)
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ZoneCfg;

    fn zc(name: &str, x: f64, y: f64, w: f64, h: f64) -> ZoneCfg {
        ZoneCfg { name: name.into(), x, y, w, h }
    }

    #[test]
    fn zones_px_left_right_overlap_one_px() {
        let work = Rect { l: 0, t: 0, r: 3440, b: 1392 };
        let zs = vec![zc("l", 0.0, 0.0, 0.5, 1.0), zc("r", 0.5, 0.0, 0.5, 1.0)];
        let px = zones_px(&zs, work, 0.0, 1.0);
        assert_eq!(px.len(), 2);
        assert_eq!(px[0].l, 0);
        assert_eq!(px[1].r, 3440);
        assert_eq!(px[1].l, px[0].r - 1);
    }

    #[test]
    fn pick_nearest_center_prefers_huge_full() {
        let work = Rect { l: 0, t: 0, r: 3440, b: 1392 };
        let zs = vec![
            zc("l", 0.0, 0.0, 0.5, 1.0),
            zc("r", 0.5, 0.0, 0.5, 1.0),
            zc("full", 0.0, 0.0, 1.0, 1.0),
        ];
        let px = zones_px(&zs, work, 0.0, 1.0);
        assert_eq!(pick_nearest(&px, 1720, 696, 0.9, 0.52), Some(2));
        assert_eq!(pick_nearest(&px, 300, 696, 0.9, 0.52), Some(0));
        assert_eq!(pick_nearest(&px, 3200, 696, 0.9, 0.52), Some(1));
    }

    #[test]
    fn pick_nearest_outside_huge_radius_uses_concrete() {
        let work = Rect { l: 0, t: 0, r: 3440, b: 1392 };
        let zs = vec![
            zc("l", 0.0, 0.0, 0.5, 1.0),
            zc("r", 0.5, 0.0, 0.5, 1.0),
            zc("full", 0.0, 0.0, 1.0, 1.0),
        ];
        let px = zones_px(&zs, work, 0.0, 1.0);
        // 距中心 300px 之外仍应落到具体分区（靠左 → left）
        assert_eq!(pick_nearest(&px, 100, 100, 0.9, 0.10), Some(0));
    }

    #[test]
    fn neighbor_moves_left_right() {
        let work = Rect { l: 0, t: 0, r: 1000, b: 500 };
        let zs = vec![zc("a", 0.0, 0.0, 0.5, 1.0), zc("b", 0.5, 0.0, 0.5, 1.0)];
        let px = zones_px(&zs, work, 0.0, 0.0);
        assert_eq!(neighbor(&px, 0, 1, 0), Some(1));
        assert_eq!(neighbor(&px, 1, -1, 0), Some(0));
    }
}
