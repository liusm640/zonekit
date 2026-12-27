//! 窗口侧：可见边界（DWM）、吸附、候选判定、按窗口找所在 zone。

use crate::win::{self, RECT};
use crate::zones::Rect;

pub fn window_rect(hwnd: win::HWND) -> Option<Rect> {
    if hwnd == 0 {
        return None;
    }
    let mut r = RECT::default();
    let ok = unsafe { win::GetWindowRect(hwnd, &mut r) };
    if ok == 0 {
        return None;
    }
    Some(Rect::from_win(r))
}

/// 肉眼可见边界（去掉 Win10/11 的不可见边框与阴影）。
pub fn visible_rect(hwnd: win::HWND) -> Option<Rect> {
    if hwnd == 0 {
        return None;
    }
    let mut r = RECT::default();
    let hr = unsafe {
        win::dwm_get_window_attribute(
            hwnd,
            win::DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut r as *mut RECT as *mut core::ffi::c_void,
            std::mem::size_of::<RECT>() as win::DWORD,
        )
    };
    if hr == 0 {
        Some(Rect::from_win(r))
    } else {
        window_rect(hwnd)
    }
}

/// 把窗口的**可见区**精确贴到 zone。
pub fn snap_to(hwnd: win::HWND, zone: Rect) -> bool {
    if hwnd == 0 {
        return false;
    }
    // 最大化/最小化窗口先还原，并**轮询等它真的退出该状态**：
    // 企业微信这类窗 restore 是异步的，只 sleep 30ms 会读到旧的整屏矩形，后面全都白算
    let zoomed = unsafe { win::IsZoomed(hwnd) != 0 };
    let iconic = unsafe { win::IsIconic(hwnd) != 0 };
    if zoomed || iconic {
        unsafe {
            win::ShowWindow(hwnd, win::SW_RESTORE);
        }
        let mut settled = false;
        for _ in 0..40 {
            if unsafe { win::IsZoomed(hwnd) == 0 && win::IsIconic(hwnd) == 0 } {
                settled = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        if !settled {
            crate::logln("[miss] 窗口还原超时（最大化状态没退出）");
            return false;
        }
    }
    let (Some(wr), Some(vr)) = (window_rect(hwnd), visible_rect(hwnd)) else {
        return false;
    };
    let ml = vr.l - wr.l;
    let mt = vr.t - wr.t;
    let mr = wr.r - vr.r;
    let mb = wr.b - vr.b;
    let x = zone.l - ml;
    let y = zone.t - mt;
    let w = zone.w() + ml + mr;
    let h = zone.b - zone.t + mt + mb;
    let flags = win::SWP_NOZORDER | win::SWP_NOACTIVATE;

    // 严格收敛：每一步都重新量 DWM 可见边框，只有「可见边框 == zone（0 偏差）」才算成功。
    // 旧逻辑「偏差 ≤2px 就认成功、修正一枪后不验证」会在 RDP/150% DPI 取整或窗口自身限制时
    // 静默留下 1~2px 缝隙（底部 2px 缝隙就是这么来的）。现在必须精确贴满，做不到就如实报 miss。
    let mut cx = x;
    let mut cy = y;
    let mut cw = w;
    let mut ch = h;
    let mut last: Option<(i32, i32, i32, i32)> = None;
    let mut applied = 0u32;
    for attempt in 0..8 {
        let f = if attempt >= 3 { flags | 0x0020 } else { flags }; // 3 次后带 SWP_FRAMECHANGED
        let ok = unsafe { win::SetWindowPos(hwnd, 0, cx, cy, cw, ch, f) };
        if ok == 0 {
            break;
        }
        applied += 1;
        // 第一枪后给 DWM 一点时间刷新可见边框，之后每次 12ms
        std::thread::sleep(std::time::Duration::from_millis(if attempt == 0 { 15 } else { 12 }));
        let Some(v) = visible_rect(hwnd) else { break };
        let dl = zone.l - v.l;
        let dt = zone.t - v.t;
        let dr = zone.r - v.r;
        let db = zone.b - v.b;
        last = Some((dl, dt, dr, db));
        if dl == 0 && dt == 0 && dr == 0 && db == 0 {
            return true;
        }
        // 偏差只在小范围内才按实测修正；大偏差说明窗口没跟上请求（被自身尺寸上限拦住），停止硬试
        if dl.abs() > 6 || dt.abs() > 6 || dr.abs() > 6 || db.abs() > 6 {
            break;
        }
        cx -= dl;
        cy -= dt;
        cw += dr - dl;
        ch += db - dt;
    }

    // 兜底：先只改尺寸、再改位置（少数 IM/自绘窗口会按自己的锚点改回去）
    unsafe {
        win::SetWindowPos(hwnd, 0, wr.l, wr.t, cw, ch, flags);
        win::SetWindowPos(hwnd, 0, cx, cy, cw, ch, flags | 0x0020);
    }
    applied += 2;
    std::thread::sleep(std::time::Duration::from_millis(15));
    if let Some(v) = visible_rect(hwnd) {
        if v.l == zone.l && v.t == zone.t && v.r == zone.r && v.b == zone.b {
            return true;
        }
    }
    // 失败：打诊断（含实测偏差），让日志能看见，而不是假装贴上了
    let err = unsafe { win::GetLastError() };
    let style = unsafe { win::GetWindowLongPtrW(hwnd, win::GWL_STYLE) };
    let ex = unsafe { win::GetWindowLongPtrW(hwnd, win::GWL_EXSTYLE) };
    let cur = visible_rect(hwnd).map(|r| (r.l, r.t, r.r, r.b));
    crate::logln(&format!(
        "[miss] snap diag err={err} style={style:#x} ex={ex:#x} cur={cur:?} want=({},{},{},{}) last={last:?} tries={applied}",
        zone.l, zone.t, zone.r, zone.b
    ));
    false
}

/// 点到标题栏时可能命中的是「装饰层」popup（企业微信的 TitleBarWindow、各种 PerryShadowWnd）：
/// 它们有 owner 指向真窗口，GetAncestor(GA_ROOT) 只会返回自己。这里沿 owner 上溯到真窗口。
fn resolve_decor_owner(mut hwnd: win::HWND) -> win::HWND {
    for _ in 0..4 {
        let style = unsafe { win::GetWindowLongPtrW(hwnd, win::GWL_STYLE) };
        let ex = unsafe { win::GetWindowLongPtrW(hwnd, win::GWL_EXSTYLE) };
        let is_popup = style & (win::WS_POPUP as isize) != 0;
        let is_deco = ex & (win::WS_EX_TOOLWINDOW | win::WS_EX_NOACTIVATE) != 0;
        if is_popup && is_deco {
            let owner = unsafe { win::GetWindow(hwnd, win::GW_OWNER) };
            if owner != 0 && unsafe { win::IsWindowVisible(owner) } != 0 {
                hwnd = owner;
                continue;
            }
        }
        break;
    }
    hwnd
}

pub fn root_from_point(x: i32, y: i32) -> win::HWND {
    unsafe {
        let h = win::WindowFromPoint(win::POINT { x, y });
        if h == 0 {
            return 0;
        }
        let root = win::GetAncestor(h, win::GA_ROOT);
        let base = if root != 0 { root } else { h };
        resolve_decor_owner(base)
    }
}

pub fn class_name(hwnd: win::HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { win::GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    if n <= 0 {
        String::new()
    } else {
        win::from_wide(&buf[..n as usize])
    }
}

pub fn proc_name(hwnd: win::HWND) -> String {
    let mut pid = 0u32;
    unsafe {
        win::GetWindowThreadProcessId(hwnd, &mut pid);
    }
    if pid == 0 {
        return String::new();
    }
    unsafe {
        let h = win::OpenProcess(0x1000, 0, pid);
        if h == 0 {
            return String::new();
        }
        let mut buf = [0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = win::QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut size);
        win::CloseHandle(h);
        if ok == 0 {
            return String::new();
        }
        let full = win::from_wide(&buf[..size as usize]);
        full.rsplit(['\\', '/']).next().unwrap_or("").to_ascii_lowercase()
    }
}

pub fn is_candidate(
    hwnd: win::HWND,
    self_pid: u32,
    exclude: &[String],
    exclude_maximized: bool,
    exclude_tool_windows: bool,
) -> bool {
    if hwnd == 0 {
        return false;
    }
    unsafe {
        if win::IsWindow(hwnd) == 0 || win::IsWindowVisible(hwnd) == 0 {
            return false;
        }
    }
    let cls = class_name(hwnd);
    if matches!(
        cls.as_str(),
        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Windows.UI.Core.CoreWindow"
    ) {
        return false;
    }
    let style = unsafe { win::GetWindowLongPtrW(hwnd, win::GWL_STYLE) };
    if exclude_maximized && style & win::WS_MAXIMIZE != 0 {
        return false;
    }
    let ex = unsafe { win::GetWindowLongPtrW(hwnd, win::GWL_EXSTYLE) };
    if exclude_tool_windows && ex & win::WS_EX_TOOLWINDOW != 0 {
        return false;
    }
    let mut pid = 0u32;
    unsafe {
        win::GetWindowThreadProcessId(hwnd, &mut pid);
    }
    if pid == self_pid {
        return false;
    }
    let proc = proc_name(hwnd);
    if !proc.is_empty() && exclude.iter().any(|p| p.eq_ignore_ascii_case(&proc)) {
        return false;
    }
    true
}

/// 窗口当前落在哪个 zone（按重叠面积 + 中心距离）。
pub fn zone_of_window(zones: &[Rect], hwnd: win::HWND) -> Option<usize> {
    let r = visible_rect(hwnd).or_else(|| window_rect(hwnd))?;
    crate::zones::pick_for_rect(zones, r)
}
