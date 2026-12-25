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

    let fits = |hwnd: win::HWND| -> bool {
        match visible_rect(hwnd) {
            Some(v) => {
                (v.l - zone.l).abs() <= 2
                    && (v.t - zone.t).abs() <= 2
                    && (v.r - zone.r).abs() <= 2
                    && (v.b - zone.b).abs() <= 2
            }
            None => false,
        }
    };

    // 第一枪：同步设置（ASYNC 会让校验来不及）
    let ok = unsafe { win::SetWindowPos(hwnd, 0, x, y, w, h, flags) };
    if ok != 0 {
        // 对齐到 2px 内就算成功；若还差 1-2px（系统对自己画的边框/最高尺寸有取整），
        // 按实测可见边框的偏差再微调一次，尽量做到 0 缝隙（0..100% 分区贴满屏幕）。
        if let Some(v) = visible_rect(hwnd) {
            let dl = zone.l - v.l;
            let dt = zone.t - v.t;
            let dr = zone.r - v.r;
            let db = zone.b - v.b;
            if dl == 0 && dt == 0 && dr == 0 && db == 0 {
                return true;
            }
            if dl.abs() <= 2 && dt.abs() <= 2 && dr.abs() <= 2 && db.abs() <= 2 {
                unsafe {
                    win::SetWindowPos(
                        hwnd,
                        0,
                        x - dl,
                        y - dt,
                        w + dr - dl,
                        h + db - dt,
                        flags,
                    );
                }
                return true;
            }
        }
    }

    // 有些 IM/自绘窗口会按自己的锚点改回去：先只改尺寸，再改位置，两枪落地
    unsafe {
        win::SetWindowPos(hwnd, 0, wr.l, wr.t, w, h, flags);
        win::SetWindowPos(hwnd, 0, x, y, w, h, flags);
    }
    if fits(hwnd) {
        return true;
    }
    // 最后一招：带上 SWP_FRAMECHANGED，让窗口重算非客户区（少数自绘窗需要这个信号）
    unsafe {
        win::SetWindowPos(hwnd, 0, x, y, w, h, flags | 0x0020);
    }
    let ok = fits(hwnd);
    if !ok {
        // 诊断：UIPI(err=5) / 子窗口 / 最小尺寸 / 自绘拒绝
        let err = unsafe { win::GetLastError() };
        let style = unsafe { win::GetWindowLongPtrW(hwnd, win::GWL_STYLE) };
        let ex = unsafe { win::GetWindowLongPtrW(hwnd, win::GWL_EXSTYLE) };
        let cur = visible_rect(hwnd).map(|r| (r.l, r.t, r.w(), r.h()));
        crate::logln(&format!(
            "[miss] snap diag err={err} style={style:#x} ex={ex:#x} cur={cur:?} want=({},{},{},{})",
            zone.l, zone.t, zone.w(), zone.h()
        ));
    }
    ok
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
