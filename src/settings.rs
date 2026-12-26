//! 设置界面：内嵌本地 Web 设置页 + HTTP API（只绑 127.0.0.1 随机端口）。
//!
//! 端点：
//!   GET  /                 → 设置页（内嵌 HTML）
//!   GET  /api/config       → 当前 config.toml 的 JSON
//!   GET  /api/defaults     → 出厂默认配置 JSON
//!   GET  /api/status       → 版本/后端
//!   POST /api/config       → 保存配置（校验 → 备份 → 原子写 → 通知主循环重载）
//!   POST /api/reload       → 重新载入配置
//!   POST /api/preview      → 预览画布 3 秒
//!   GET  /api/update/check → 查询 GitHub 最新 Release（当前版本 / 最新版本 / 是否有更新）
//!   POST /api/update/apply → 一键更新（后台检查 + 下载 + 替换 + 重启）
//!
//! 安全：仅监听回环；POST 需带 `X-ZoneKit: 1` 头，且 Host 必须是本机端口。

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

use crate::config::{self, Config};

const HTML: &str = include_str!("../assets/settings.html");

/// 主循环每拍检查这两个标志
pub static RELOAD_REQ: AtomicBool = AtomicBool::new(false);
pub static PREVIEW_REQ: AtomicBool = AtomicBool::new(false);

static PORT: OnceLock<u16> = OnceLock::new();

fn port_file() -> Option<std::path::PathBuf> {
    std::env::var("LOCALAPPDATA")
        .ok()
        .map(|d| std::path::Path::new(&d).join("zonekit").join("port.txt"))
}

fn write_port_file(port: u16) {
    if let Some(p) = port_file() {
        if let Some(parent) = p.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&p, port.to_string());
    }
}

/// 启动本地设置服务（幂等）。端口随机，写入 `%LOCALAPPDATA%\zonekit\port.txt`。
pub fn start() {
    if PORT.get().is_some() {
        return;
    }
    let listener = match TcpListener::bind("127.0.0.1:0") {
        Ok(l) => l,
        Err(e) => {
            crate::logln(&format!("[settings] bind failed: {e}"));
            return;
        }
    };
    let port = match listener.local_addr() {
        Ok(a) => a.port(),
        Err(_) => return,
    };
    let _ = PORT.set(port);
    write_port_file(port);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            match stream {
                Ok(s) => {
                    std::thread::spawn(move || handle(s));
                }
                Err(_) => continue,
            }
        }
    });
    crate::logln(&format!("[settings] listening http://127.0.0.1:{port}/"));
}

/// 运行中实例的设置页地址（优先用本进程端口，否则读 port.txt 并探测是否可达）。
pub fn url() -> Option<String> {
    if let Some(p) = PORT.get() {
        return Some(format!("http://127.0.0.1:{p}/"));
    }
    let txt = std::fs::read_to_string(port_file()?).ok()?;
    let p: u16 = txt.trim().parse().ok()?;
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], p));
    if TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok() {
        Some(format!("http://127.0.0.1:{p}/"))
    } else {
        None
    }
}

/// 在浏览器里打开设置页（没有运行实例时记一行日志）。
pub fn open_in_browser() {
    match url() {
        Some(u) => crate::open_url(&u),
        None => crate::logln("[settings] no running instance (settings page unavailable)"),
    }
}

fn handle(mut stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let mut buf: Vec<u8> = Vec::with_capacity(4096);
    let mut tmp = [0u8; 4096];
    let header_end;
    loop {
        match stream.read(&mut tmp) {
            Ok(0) => return,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if let Some(pos) = find_subslice(&buf, b"\r\n\r\n") {
                    header_end = pos + 4;
                    break;
                }
                if buf.len() > 64 * 1024 {
                    return;
                }
            }
            Err(_) => return,
        }
    }

    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = head.split("\r\n");
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("/").to_string();
    let path = target.split('?').next().unwrap_or("/").to_string();

    let mut content_length = 0usize;
    let mut host_ok = false;
    let mut x_zk = false;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let k = k.trim().to_ascii_lowercase();
            let v = v.trim();
            match k.as_str() {
                "content-length" => content_length = v.parse().unwrap_or(0),
                "host" => host_ok = v.starts_with("127.0.0.1:") || v.starts_with("localhost:"),
                "x-zonekit" => x_zk = v == "1",
                _ => {}
            }
        }
    }
    if content_length > 2 * 1024 * 1024 {
        respond(&mut stream, 413, "application/json", "{\"ok\":false,\"error\":\"body too large\"}");
        return;
    }
    let mut body = buf[header_end..].to_vec();
    while body.len() < content_length {
        match stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => body.extend_from_slice(&tmp[..n]),
            Err(_) => break,
        }
    }
    body.truncate(content_length);

    if !host_ok {
        respond(&mut stream, 403, "application/json", "{\"ok\":false,\"error\":\"bad host\"}");
        return;
    }

    match (method.as_str(), path.as_str()) {
        ("GET", "/") | ("GET", "/index.html") => {
            respond(&mut stream, 200, "text/html; charset=utf-8", HTML)
        }
        ("GET", "/api/config") => match serde_json::to_string(&Config::load(&crate::config_path())) {
            Ok(j) => respond(&mut stream, 200, "application/json", &j),
            Err(e) => respond(&mut stream, 500, "application/json", &err_json(&e.to_string())),
        },
        ("GET", "/api/defaults") => {
            match serde_json::to_string(&Config::builtin_default()) {
                Ok(j) => respond(&mut stream, 200, "application/json", &j),
                Err(e) => respond(&mut stream, 500, "application/json", &err_json(&e.to_string())),
            }
        }
        ("GET", "/api/screen") => {
            // 当前主显示器工作区尺寸（不含任务栏，供设置页预览按真实比例绘制）
            match crate::zones::monitors().first() {
                Some(m) => {
                    let j = format!("{{\"ok\":true,\"w\":{},\"h\":{}}}", m.work.w(), m.work.h());
                    respond(&mut stream, 200, "application/json", &j)
                }
                None => respond(&mut stream, 200, "application/json", "{\"ok\":false}"),
            }
        }
        ("GET", "/api/status") => {
            let cfg = Config::load(&crate::config_path());
            let j = format!(
                "{{\"ok\":true,\"version\":\"{}\",\"backend\":\"{}\"}}",
                env!("CARGO_PKG_VERSION"),
                cfg.renderer.backend.replace('"', "")
            );
            respond(&mut stream, 200, "application/json", &j)
        }
        ("GET", "/api/update/check") => match crate::update::fetch_latest() {
            Ok(i) => {
                let j = format!(
                    "{{\"ok\":true,\"current\":\"{}\",\"latest\":\"{}\",\"available\":{},\"zip_url\":\"{}\"}}",
                    i.current,
                    i.latest,
                    i.available,
                    i.zip_url.replace('"', "")
                );
                respond(&mut stream, 200, "application/json", &j)
            }
            Err(e) => respond(&mut stream, 200, "application/json", &err_json(&e)),
        },
        ("POST", "/api/update/apply") => {
            if !x_zk {
                respond(&mut stream, 403, "application/json", "{\"ok\":false,\"error\":\"missing X-ZoneKit header\"}");
                return;
            }
            std::thread::spawn(|| match crate::update::update_now() {
                Ok(msg) => crate::logln(&format!("[update] 设置页一键更新：{msg}")),
                Err(e) => crate::logln(&format!("[update] 设置页一键更新失败：{e}")),
            });
            respond(&mut stream, 200, "application/json", "{\"ok\":true,\"started\":true}")
        }
        ("POST", "/api/config") => {
            if !x_zk {
                respond(&mut stream, 403, "application/json", "{\"ok\":false,\"error\":\"missing X-ZoneKit header\"}");
                return;
            }
            let text = String::from_utf8_lossy(&body).to_string();
            let mut cfg: Config = match serde_json::from_str(&text) {
                Ok(c) => c,
                Err(e) => {
                    respond(&mut stream, 400, "application/json", &err_json(&format!("JSON 解析失败: {e}")));
                    return;
                }
            };
            if cfg.zones.is_empty() {
                respond(&mut stream, 400, "application/json", &err_json("至少保留一个分区"));
                return;
            }
            config::sanitize(&mut cfg);
            match cfg.save(&crate::config_path()) {
                Ok(()) => {
                    RELOAD_REQ.store(true, Ordering::Relaxed);
                    crate::logln("[settings] config saved, reload requested");
                    respond(&mut stream, 200, "application/json", "{\"ok\":true}");
                }
                Err(e) => respond(&mut stream, 500, "application/json", &err_json(&e)),
            }
        }
        ("POST", "/api/reload") => {
            if !x_zk {
                respond(&mut stream, 403, "application/json", "{\"ok\":false,\"error\":\"missing X-ZoneKit header\"}");
                return;
            }
            RELOAD_REQ.store(true, Ordering::Relaxed);
            respond(&mut stream, 200, "application/json", "{\"ok\":true}");
        }
        ("POST", "/api/preview") => {
            if !x_zk {
                respond(&mut stream, 403, "application/json", "{\"ok\":false,\"error\":\"missing X-ZoneKit header\"}");
                return;
            }
            PREVIEW_REQ.store(true, Ordering::Relaxed);
            respond(&mut stream, 200, "application/json", "{\"ok\":true}");
        }
        ("GET", "/favicon.ico") => respond(&mut stream, 204, "image/x-icon", ""),
        _ => respond(&mut stream, 404, "application/json", "{\"ok\":false,\"error\":\"not found\"}"),
    }
}

fn err_json(msg: &str) -> String {
    let escaped = msg.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', " ");
    format!("{{\"ok\":false,\"error\":\"{escaped}\"}}")
}

fn find_subslice(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn respond(stream: &mut TcpStream, code: u16, ctype: &str, body: &str) {
    let reason = match code {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        413 => "Payload Too Large",
        500 => "Internal Server Error",
        _ => "OK",
    };
    let head = format!(
        "HTTP/1.1 {code} {reason}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body.as_bytes());
    let _ = stream.flush();
}
