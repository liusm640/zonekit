//! 最小 Win32 FFI 声明（不引 windows crate：编译更快、体积更小、GNU 工具链零坑）。

#![allow(non_snake_case, non_camel_case_types, dead_code)]

pub type HWND = isize;
pub type HMONITOR = isize;
pub type HDC = isize;
pub type HINSTANCE = isize;
pub type HBITMAP = isize;
pub type HGDIOBJ = isize;
pub type HHOOK = isize;
pub type LRESULT = isize;
pub type WPARAM = usize;
pub type LPARAM = isize;
pub type BOOL = i32;
pub type DWORD = u32;
pub type UINT = u32;
pub type WCHAR = u16;
pub type ATOM = u16;

pub const WM_DESTROY: UINT = 0x0002;
pub const WM_CLOSE: UINT = 0x0010;
pub const WM_QUIT: UINT = 0x0012;
pub const WM_TIMER: UINT = 0x0113;
pub const WM_DISPLAYCHANGE: UINT = 0x007E;
pub const WM_SETTINGCHANGE: UINT = 0x001A;
pub const WM_DPICHANGED: UINT = 0x02E0;

pub const WH_MOUSE_LL: i32 = 14;
pub const WH_KEYBOARD_LL: i32 = 13;

pub const WM_MOUSEMOVE: WPARAM = 0x0200;
pub const WM_LBUTTONDOWN: WPARAM = 0x0201;
pub const WM_LBUTTONUP: WPARAM = 0x0202;
pub const WM_RBUTTONDOWN: WPARAM = 0x0204;
pub const WM_RBUTTONUP: WPARAM = 0x0205;
pub const WM_KEYDOWN: WPARAM = 0x0100;
pub const WM_KEYUP: WPARAM = 0x0101;
pub const WM_SYSKEYDOWN: WPARAM = 0x0104;
pub const WM_SYSKEYUP: WPARAM = 0x0105;

pub const GWL_STYLE: i32 = -16;
pub const GWL_EXSTYLE: i32 = -20;
pub const WS_MAXIMIZE: isize = 0x0100_0000;
pub const WS_EX_TOOLWINDOW: isize = 0x0000_0080;
pub const WS_EX_LAYERED: isize = 0x0008_0000;
pub const WS_EX_TRANSPARENT: isize = 0x0000_0020;
pub const WS_EX_NOACTIVATE: isize = 0x0800_0000;
pub const WS_EX_TOPMOST: isize = 0x0000_0008;
pub const WS_POPUP: UINT = 0x8000_0000;

pub const HWND_TOPMOST: HWND = -1;
pub const SWP_NOMOVE: UINT = 0x0002;
pub const SWP_NOZORDER: UINT = 0x0004;
pub const SWP_NOSIZE: UINT = 0x0001;
pub const SWP_NOACTIVATE: UINT = 0x0010;
pub const SWP_ASYNCWINDOWPOS: UINT = 0x4000;
pub const SW_HIDE: i32 = 0;
pub const SW_SHOWNA: i32 = 8;
pub const SW_RESTORE: i32 = 9;

pub const GA_ROOT: UINT = 2;
pub const MONITOR_DEFAULTTONEAREST: UINT = 2;
pub const DWMWA_EXTENDED_FRAME_BOUNDS: u32 = 9;

pub const VK_LBUTTON: i32 = 0x01;
pub const VK_RBUTTON: i32 = 0x02;
pub const VK_SHIFT: i32 = 0x10;
pub const VK_ESCAPE: i32 = 0x1B;
pub const VK_CONTROL: i32 = 0x11;
pub const VK_MENU: i32 = 0x12;
pub const VK_LWIN: i32 = 0x5B;
pub const VK_RWIN: i32 = 0x5C;
pub const VK_LEFT: i32 = 0x25;
pub const VK_UP: i32 = 0x26;
pub const VK_RIGHT: i32 = 0x27;
pub const VK_DOWN: i32 = 0x28;

pub const ULW_ALPHA: DWORD = 2;
pub const AC_SRC_OVER: u8 = 0;
pub const AC_SRC_ALPHA: u8 = 1;
pub const DIB_RGB_COLORS: UINT = 0;

pub const PM_REMOVE: UINT = 1;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct RECT {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct POINT {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SIZE {
    pub cx: i32,
    pub cy: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct MONITORINFOEXW {
    pub cbSize: DWORD,
    pub rcMonitor: RECT,
    pub rcWork: RECT,
    pub dwFlags: DWORD,
    pub szDevice: [WCHAR; 32],
}

impl Default for MONITORINFOEXW {
    fn default() -> Self {
        Self {
            cbSize: std::mem::size_of::<MONITORINFOEXW>() as DWORD,
            rcMonitor: RECT::default(),
            rcWork: RECT::default(),
            dwFlags: 0,
            szDevice: [0; 32],
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct MSLLHOOKSTRUCT {
    pub pt: POINT,
    pub mouseData: DWORD,
    pub flags: DWORD,
    pub time: DWORD,
    pub dwExtraInfo: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct KBDLLHOOKSTRUCT {
    pub vkCode: DWORD,
    pub scanCode: DWORD,
    pub flags: DWORD,
    pub time: DWORD,
    pub dwExtraInfo: usize,
}

#[repr(C)]
pub struct WNDCLASSW {
    pub style: UINT,
    pub lpfnWndProc: Option<unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM) -> LRESULT>,
    pub cbClsExtra: i32,
    pub cbWndExtra: i32,
    pub hInstance: HINSTANCE,
    pub hIcon: isize,
    pub hCursor: isize,
    pub hbrBackground: isize,
    pub lpszMenuName: *const WCHAR,
    pub lpszClassName: *const WCHAR,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct BITMAPINFOHEADER {
    pub biSize: DWORD,
    pub biWidth: i32,
    pub biHeight: i32,
    pub biPlanes: u16,
    pub biBitCount: u16,
    pub biCompression: DWORD,
    pub biSizeImage: DWORD,
    pub biXPelsPerMeter: i32,
    pub biYPelsPerMeter: i32,
    pub biClrUsed: DWORD,
    pub biClrImportant: DWORD,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct BITMAPINFO {
    pub bmiHeader: BITMAPINFOHEADER,
    pub bmiColors: [DWORD; 3],
}

impl Default for BITMAPINFO {
    fn default() -> Self {
        Self {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as DWORD,
                biWidth: 0,
                biHeight: 0,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: 0,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [0; 3],
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct BLENDFUNCTION {
    pub BlendOp: u8,
    pub BlendFlags: u8,
    pub SourceConstantAlpha: u8,
    pub AlphaFormat: u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct MSG {
    pub hwnd: HWND,
    pub message: UINT,
    pub wParam: WPARAM,
    pub lParam: LPARAM,
    pub time: DWORD,
    pub pt: POINT,
    /// Win8+ 新增字段；漏掉会让 GetMessage 写越界、DispatchMessage 失效
    pub lPrivate: DWORD,
}

pub type WNDPROC = unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM) -> LRESULT;
pub type HOOKPROC = unsafe extern "system" fn(i32, WPARAM, LPARAM) -> LRESULT;
pub type MONITORENUMPROC =
    unsafe extern "system" fn(HMONITOR, HDC, *mut RECT, LPARAM) -> BOOL;
pub type WNDENUMPROC = unsafe extern "system" fn(HWND, LPARAM) -> BOOL;

#[link(name = "user32")]
extern "system" {
    pub fn RegisterClassW(lpWndClass: *const WNDCLASSW) -> ATOM;
    pub fn RegisterWindowMessageW(lpString: *const WCHAR) -> UINT;
    pub fn CreateWindowExW(
        dwExStyle: DWORD,
        lpClassName: *const WCHAR,
        lpWindowName: *const WCHAR,
        dwStyle: DWORD,
        x: i32,
        y: i32,
        nWidth: i32,
        nHeight: i32,
        hWndParent: HWND,
        hMenu: isize,
        hInstance: HINSTANCE,
        lpParam: *mut core::ffi::c_void,
    ) -> HWND;
    pub fn DefWindowProcW(hWnd: HWND, msg: UINT, wParam: WPARAM, lParam: LPARAM) -> LRESULT;
    pub fn DestroyWindow(hWnd: HWND) -> BOOL;
    pub fn SetWindowsHookExW(
        idHook: i32,
        lpfn: Option<HOOKPROC>,
        hmod: HINSTANCE,
        dwThreadId: DWORD,
    ) -> HHOOK;
    pub fn UnhookWindowsHookEx(hhk: HHOOK) -> BOOL;
    pub fn CallNextHookEx(hhk: HHOOK, nCode: i32, wParam: WPARAM, lParam: LPARAM) -> LRESULT;
    pub fn GetMessageW(lpMsg: *mut MSG, hWnd: HWND, min: UINT, max: UINT) -> BOOL;
    pub fn PeekMessageW(lpMsg: *mut MSG, hWnd: HWND, min: UINT, max: UINT, remove: UINT) -> BOOL;
    pub fn TranslateMessage(lpMsg: *const MSG) -> BOOL;
    pub fn DispatchMessageW(lpMsg: *const MSG) -> LRESULT;
    pub fn PostMessageW(hWnd: HWND, msg: UINT, wParam: WPARAM, lParam: LPARAM) -> BOOL;
    pub fn PostQuitMessage(code: i32);
    pub fn SetTimer(hWnd: HWND, id: usize, ms: UINT, proc: Option<isize>) -> usize;
    pub fn KillTimer(hWnd: HWND, id: usize) -> BOOL;
    pub fn GetCursorPos(pt: *mut POINT) -> BOOL;
    pub fn GetAsyncKeyState(vk: i32) -> i16;
    pub fn WindowFromPoint(pt: POINT) -> HWND;
    pub fn GetAncestor(hwnd: HWND, flags: UINT) -> HWND;
    pub fn GetWindowRect(hWnd: HWND, rect: *mut RECT) -> BOOL;
    pub fn SetWindowPos(
        hWnd: HWND,
        after: HWND,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        flags: UINT,
    ) -> BOOL;
    pub fn ShowWindow(hWnd: HWND, cmd: i32) -> BOOL;
    pub fn IsWindow(hWnd: HWND) -> BOOL;
    pub fn IsWindowVisible(hWnd: HWND) -> BOOL;
    pub fn GetWindowLongPtrW(hWnd: HWND, index: i32) -> isize;
    pub fn SetWindowLongPtrW(hWnd: HWND, index: i32, value: isize) -> isize;
    pub fn GetClassNameW(hWnd: HWND, buf: *mut WCHAR, max: i32) -> i32;
    pub fn GetWindowTextLengthW(hWnd: HWND) -> i32;
    pub fn GetWindowTextW(hWnd: HWND, buf: *mut WCHAR, max: i32) -> i32;
    pub fn GetWindowThreadProcessId(hWnd: HWND, pid: *mut DWORD) -> DWORD;
    pub fn EnumWindows(proc: Option<WNDENUMPROC>, lparam: LPARAM) -> BOOL;
    pub fn MonitorFromPoint(pt: POINT, flags: UINT) -> HMONITOR;
    pub fn GetMonitorInfoW(mon: HMONITOR, info: *mut MONITORINFOEXW) -> BOOL;
    pub fn EnumDisplayMonitors(
        hdc: HDC,
        clip: *const RECT,
        proc: Option<MONITORENUMPROC>,
        lparam: LPARAM,
    ) -> BOOL;
    pub fn GetDC(hWnd: HWND) -> HDC;
    pub fn ReleaseDC(hWnd: HWND, hdc: HDC) -> i32;
    pub fn UpdateLayeredWindow(
        hWnd: HWND,
        hdcDst: HDC,
        pptDst: *const POINT,
        psize: *const SIZE,
        hdcSrc: HDC,
        pptSrc: *const POINT,
        crKey: DWORD,
        pblend: *const BLENDFUNCTION,
        dwFlags: DWORD,
    ) -> BOOL;
    pub fn SetProcessDpiAwarenessContext(value: isize) -> BOOL;
    pub fn GetSystemMetrics(index: i32) -> i32;
    pub fn InvalidateRect(hWnd: HWND, rect: *const RECT, erase: BOOL) -> BOOL;
    pub fn GetForegroundWindow() -> HWND;
    pub fn MsgWaitForMultipleObjectsEx(
        count: DWORD,
        handles: *const isize,
        ms: DWORD,
        wake_mask: DWORD,
        flags: DWORD,
    ) -> DWORD;
}

#[link(name = "gdi32")]
extern "system" {
    pub fn CreateCompatibleDC(hdc: HDC) -> HDC;
    pub fn CreateDIBSection(
        hdc: HDC,
        pbmi: *const BITMAPINFO,
        usage: UINT,
        ppvBits: *mut *mut core::ffi::c_void,
        hSection: isize,
        offset: DWORD,
    ) -> HBITMAP;
    pub fn SelectObject(hdc: HDC, obj: HGDIOBJ) -> HGDIOBJ;
    pub fn DeleteObject(obj: HGDIOBJ) -> BOOL;
    pub fn DeleteDC(hdc: HDC) -> BOOL;
}

// dwmapi / shcore 在 rustup 的 GNU sysroot 里没有 import library，
// 走 GetProcAddress 动态加载：零链接依赖、缺失时优雅降级。

#[link(name = "kernel32")]
extern "system" {
    pub fn LoadLibraryW(name: *const WCHAR) -> isize;
    pub fn GetProcAddress(module: isize, name: *const u8) -> *mut core::ffi::c_void;
}

type DwmGetFn = unsafe extern "system" fn(HWND, u32, *mut core::ffi::c_void, DWORD) -> i32;
type DpiFn = unsafe extern "system" fn(HMONITOR, i32, *mut u32, *mut u32) -> i32;

pub fn proc_addr(dll: &str, sym: &str) -> *mut core::ffi::c_void {
    unsafe {
        let name = wide(dll);
        let module = LoadLibraryW(name.as_ptr());
        if module == 0 {
            return std::ptr::null_mut();
        }
        let mut sym_buf = Vec::with_capacity(sym.len() + 1);
        sym_buf.extend_from_slice(sym.as_bytes());
        sym_buf.push(0);
        GetProcAddress(module, sym_buf.as_ptr())
    }
}

pub fn dwm_get_window_attribute(hwnd: HWND, attr: u32, pv: *mut core::ffi::c_void, cb: DWORD) -> i32 {
    use std::sync::OnceLock;
    static FN: OnceLock<usize> = OnceLock::new();
    let addr = *FN.get_or_init(|| proc_addr("dwmapi.dll", "DwmGetWindowAttribute") as usize);
    if addr == 0 {
        return -1;
    }
    let f: DwmGetFn = unsafe { std::mem::transmute(addr) };
    unsafe { f(hwnd, attr, pv, cb) }
}

pub fn get_dpi_for_monitor(hmon: HMONITOR, dpi_type: i32, dx: *mut u32, dy: *mut u32) -> i32 {
    use std::sync::OnceLock;
    static FN: OnceLock<usize> = OnceLock::new();
    let addr = *FN.get_or_init(|| proc_addr("shcore.dll", "GetDpiForMonitor") as usize);
    if addr == 0 {
        unsafe {
            *dx = 96;
            *dy = 96;
        }
        return 0;
    }
    let f: DpiFn = unsafe { std::mem::transmute(addr) };
    unsafe { f(hmon, dpi_type, dx, dy) }
}

#[link(name = "kernel32")]
extern "system" {
    pub fn GetModuleHandleW(name: *const WCHAR) -> HINSTANCE;
    pub fn OpenProcess(access: DWORD, inherit: BOOL, pid: DWORD) -> isize;
    pub fn QueryFullProcessImageNameW(
        handle: isize,
        flags: DWORD,
        buf: *mut WCHAR,
        size: *mut DWORD,
    ) -> BOOL;
    pub fn CloseHandle(handle: isize) -> BOOL;
    pub fn GetTickCount64() -> u64;
}

pub fn wide(s: &str) -> Vec<WCHAR> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn from_wide(buf: &[WCHAR]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

pub fn rect_from(r: RECT) -> (i32, i32, i32, i32) {
    (r.left, r.top, r.right, r.bottom)
}


// ---------------- 托盘 / 菜单 ----------------

pub const NIM_ADD: DWORD = 0;
pub const NIM_MODIFY: DWORD = 1;
pub const NIM_DELETE: DWORD = 2;
pub const NIF_MESSAGE: DWORD = 0x1;
pub const NIF_ICON: DWORD = 0x2;
pub const NIF_TIP: DWORD = 0x4;
pub const NIF_INFO: DWORD = 0x10;
pub const WM_APP: UINT = 0x8000;
pub const WM_COMMAND: UINT = 0x0111;
pub const WM_RBUTTONUP_MSG: u32 = 0x0205;
pub const TPM_RIGHTBUTTON: UINT = 0x0002;
pub const TPM_RETURNCMD: UINT = 0x0100;
pub const MF_STRING: UINT = 0x0000;
pub const MF_SEPARATOR: UINT = 0x0800;
pub const IDI_APPLICATION: usize = 32512;
pub const SW_SHOWNORMAL: i32 = 1;

#[repr(C)]
pub struct NOTIFYICONDATAW {
    pub cbSize: DWORD,
    pub hWnd: HWND,
    pub uID: UINT,
    pub uFlags: UINT,
    pub uCallbackMessage: UINT,
    pub hIcon: isize,
    pub szTip: [WCHAR; 128],
    pub dwState: DWORD,
    pub dwStateMask: DWORD,
    pub szInfo: [WCHAR; 256],
    pub uTimeoutOrVersion: UINT,
    pub szInfoTitle: [WCHAR; 64],
    pub dwInfoFlags: DWORD,
    pub guidItem: [u8; 16],
    pub hBalloonIcon: isize,
}

impl Default for NOTIFYICONDATAW {
    fn default() -> Self {
        Self {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as DWORD,
            hWnd: 0,
            uID: 0,
            uFlags: 0,
            uCallbackMessage: 0,
            hIcon: 0,
            szTip: [0; 128],
            dwState: 0,
            dwStateMask: 0,
            szInfo: [0; 256],
            uTimeoutOrVersion: 0,
            szInfoTitle: [0; 64],
            dwInfoFlags: 0,
            guidItem: [0; 16],
            hBalloonIcon: 0,
        }
    }
}

#[link(name = "shell32")]
extern "system" {
    pub fn Shell_NotifyIconW(msg: DWORD, data: *const NOTIFYICONDATAW) -> BOOL;
    pub fn ShellExecuteW(
        hwnd: HWND,
        op: *const WCHAR,
        file: *const WCHAR,
        params: *const WCHAR,
        dir: *const WCHAR,
        show: i32,
    ) -> isize;
}

#[link(name = "user32")]
extern "system" {
    pub fn LoadIconW(instance: isize, name: usize) -> isize;
    pub fn CreatePopupMenu() -> isize;
    pub fn AppendMenuW(menu: isize, flags: UINT, id: usize, text: *const WCHAR) -> BOOL;
    pub fn TrackPopupMenu(
        menu: isize,
        flags: UINT,
        x: i32,
        y: i32,
        reserved: i32,
        hwnd: HWND,
        rect: *const RECT,
    ) -> i32;
    pub fn DestroyMenu(menu: isize) -> BOOL;
    pub fn SetForegroundWindow(hwnd: HWND) -> BOOL;
}

#[link(name = "kernel32")]
extern "system" {
    pub fn LocalFree(mem: isize) -> isize;
}

#[link(name = "kernel32")]
extern "system" {
    pub fn GetLastError() -> DWORD;
    pub fn SetLastError(code: DWORD);
}

#[link(name = "user32")]
extern "system" {
    pub fn IsZoomed(hWnd: HWND) -> BOOL;
    pub fn IsIconic(hWnd: HWND) -> BOOL;
}

pub const GW_OWNER: UINT = 4;

#[link(name = "user32")]
extern "system" {
    pub fn GetWindow(hWnd: HWND, cmd: UINT) -> HWND;
}

pub const IMAGE_ICON: UINT = 1;
pub const LR_LOADFROMFILE: UINT = 0x0010;
pub const LR_DEFAULTSIZE: UINT = 0x0040;

#[link(name = "user32")]
extern "system" {
    pub fn LoadImageW(
        hinst: isize,
        name: *const WCHAR,
        typ: UINT,
        cx: i32,
        cy: i32,
        fuLoad: UINT,
    ) -> isize;
}

#[link(name = "kernel32")]
extern "system" {
    pub fn CreateMutexW(attrs: *const core::ffi::c_void, initial: i32, name: *const WCHAR) -> isize;
}


#[link(name = "kernel32")]
extern "system" {
    pub fn CreateFileW(
        name: *const WCHAR,
        access: DWORD,
        share: DWORD,
        sec: *const core::ffi::c_void,
        disp: DWORD,
        flags: DWORD,
        templ: isize,
    ) -> isize;
    pub fn GetCurrentThreadId() -> DWORD;
}


// ---------------- 进程枚举（升级接管用） ----------------

pub const TH32CS_SNAPPROCESS: DWORD = 0x0000_0002;

#[repr(C)]
pub struct PROCESSENTRY32W {
    pub dwSize: DWORD,
    pub cntUsage: DWORD,
    pub th32ProcessID: DWORD,
    pub th32DefaultHeapID: usize,
    pub th32ModuleID: DWORD,
    pub cntThreads: DWORD,
    pub th32ParentProcessID: DWORD,
    pub pcPriClassBase: i32,
    pub dwFlags: DWORD,
    pub szExeFile: [WCHAR; 260],
}

#[link(name = "kernel32")]
extern "system" {
    pub fn CreateToolhelp32Snapshot(flags: DWORD, pid: DWORD) -> isize;
    pub fn Process32FirstW(snap: isize, entry: *mut PROCESSENTRY32W) -> BOOL;
    pub fn Process32NextW(snap: isize, entry: *mut PROCESSENTRY32W) -> BOOL;
    pub fn TerminateProcess(h: isize, code: u32) -> BOOL;
}


// ---------------- 自绘标题栏 / 标签拖动转换 ----------------

pub const WM_NCHITTEST: UINT = 0x0084;
pub const WM_NCLBUTTONDOWN: UINT = 0x00A1;
pub const HTCLIENT: isize = 1;
pub const HTCAPTION: isize = 2;
pub const SMTO_ABORTIFHUNG: UINT = 0x0002;
pub const LLMHF_INJECTED: DWORD = 0x0000_0001;

#[link(name = "user32")]
extern "system" {
    pub fn SendMessageTimeoutW(
        hwnd: HWND,
        msg: UINT,
        wparam: WPARAM,
        lparam: LPARAM,
        flags: UINT,
        timeout: UINT,
        result: *mut usize,
    ) -> LRESULT;
    pub fn GetDpiForWindow(hwnd: HWND) -> UINT;
}


pub const MOUSEEVENTF_MOVE: DWORD = 0x0001;
pub const MOUSEEVENTF_LEFTDOWN: DWORD = 0x0002;
pub const MOUSEEVENTF_LEFTUP: DWORD = 0x0004;
pub const MOUSEEVENTF_RIGHTDOWN: DWORD = 0x0008;
pub const MOUSEEVENTF_RIGHTUP: DWORD = 0x0010;
pub const MOUSEEVENTF_ABSOLUTE: DWORD = 0x8000;
/// 绝对坐标按整个虚拟桌面（多显示器）映射，而不是只映射主显示器
pub const MOUSEEVENTF_VIRTUALDESK: DWORD = 0x4000;

pub const SM_XVIRTUALSCREEN: i32 = 76;
pub const SM_YVIRTUALSCREEN: i32 = 77;
pub const SM_CXVIRTUALSCREEN: i32 = 78;
pub const SM_CYVIRTUALSCREEN: i32 = 79;

#[link(name = "user32")]
extern "system" {
    pub fn mouse_event(flags: DWORD, dx: DWORD, dy: DWORD, data: DWORD, extra: usize);
}


#[link(name = "user32")]
extern "system" {
    pub fn keybd_event(vk: u8, scan: u8, flags: u32, extra: usize);
}
