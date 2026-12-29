//! 自动更新（默认关闭，[update] enabled = false）：定期检查 GitHub Release 是否有新版本，下载便携包里的 zonekit.exe，
//! 通过一个隐藏的 PowerShell 脚本替换当前 exe 并拉起新实例（走 zonekit.takeover 接管）。
//!
//! - 触发：启动约 25 秒后检查一次，之后每 `update.check_interval_hours` 小时检查一次
//! - 开关：`[update] enabled = false`（默认关闭）；设置页「自动更新」可手动打开
//! - 网络：调用系统自带 `curl.exe` 访问 api.github.com（失败下次重试）；所有子进程都用
//!   CREATE_NO_WINDOW 启动，GUI 进程下也不会弹黑框

use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

const REPO: &str = "liusm640/zonekit";
const API_LATEST: &str = "https://api.github.com/repos/liusm640/zonekit/releases/latest";
/// GUI 子系统进程直接起控制台子进程（curl/tar/powershell）会弹可见黑框；
/// 更新检查/下载/解包/替换全部带这个标志，静默执行。
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub struct UpdateInfo {
    pub version: String,
    pub zip_url: String,
}

fn curl() -> String {
    let sys = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let p = format!("{sys}\\System32\\curl.exe");
    if std::path::Path::new(&p).exists() {
        p
    } else {
        "curl".into()
    }
}

fn parse_ver(s: &str) -> Vec<u64> {
    s.trim_start_matches(|c| c == 'v' || c == 'V')
        .split(|c| c == '.' || c == '-')
        .map(|p| {
            let digits: String = p.chars().take_while(|c| c.is_ascii_digit()).collect();
            digits.parse::<u64>().unwrap_or(0)
        })
        .collect()
}

/// latest 是否比 current 新（按 x.y.z 数字段比较）
pub fn is_newer(latest: &str, current: &str) -> bool {
    let a = parse_ver(latest);
    let b = parse_ver(current);
    for i in 0..a.len().max(b.len()) {
        let x = *a.get(i).unwrap_or(&0);
        let y = *b.get(i).unwrap_or(&0);
        if x != y {
            return x > y;
        }
    }
    false
}

/// 最新 Release 信息（不管有没有更新）——供设置页「检查更新」/ 一键更新显示
#[derive(Clone, Debug)]
pub struct LatestInfo {
    pub current: String,
    pub latest: String,
    pub available: bool,
    pub zip_url: String,
}

/// 查询 GitHub 最新 Release（总是返回版本对比结果）
pub fn fetch_latest() -> Result<LatestInfo, String> {
    let out = Command::new(curl())
        .args([
            "-sL",
            "--max-time",
            "25",
            "-H",
            "User-Agent: zonekit-updater",
            "-H",
            "Accept: application/vnd.github+json",
            API_LATEST,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("curl: {e}"))?;
    if !out.status.success() {
        return Err(format!("curl exit {:?}", out.status.code()));
    }
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("json: {e}"))?;
    let tag = v
        .get("tag_name")
        .and_then(|t| t.as_str())
        .ok_or_else(|| "no tag_name in release".to_string())?;
    let latest = tag.trim_start_matches(|c| c == 'v' || c == 'V').to_string();
    let current = env!("CARGO_PKG_VERSION").to_string();
    let available = is_newer(&latest, &current);
    let mut zip_url = String::new();
    if let Some(arr) = v.get("assets").and_then(|a| a.as_array()) {
        for a in arr {
            let name = a.get("name").and_then(|n| n.as_str()).unwrap_or("");
            let url = a.get("browser_download_url").and_then(|u| u.as_str()).unwrap_or("");
            if name.ends_with("-portable.zip") {
                zip_url = url.to_string();
                break;
            }
        }
    }
    Ok(LatestInfo { current, latest, available, zip_url })
}

/// 查询 GitHub 最新 Release；有新版本返回 UpdateInfo，否则 Ok(None)
pub fn check_once() -> Result<Option<UpdateInfo>, String> {
    let info = fetch_latest()?;
    if !info.available {
        return Ok(None);
    }
    if info.zip_url.is_empty() {
        return Err(format!("release {} has no portable zip asset", info.latest));
    }
    crate::logln(&format!("[update] newer release v{} found ({})", info.latest, url_host(&info.zip_url)));
    Ok(Some(UpdateInfo { version: info.latest, zip_url: info.zip_url }))
}

/// 主动更新（一键更新）：检查 → 下载 → 解包 → 替换 exe 并重启接管。阻塞调用，适合放后台线程。
pub fn update_now() -> Result<String, String> {
    match check_once()? {
        Some(info) => {
            apply(&info)?;
            Ok(format!("正在升级到 v{}（下载完成后自动替换并重启）", info.version))
        }
        None => Ok(format!("已是最新版本（v{}）", env!("CARGO_PKG_VERSION"))),
    }
}

fn url_host(u: &str) -> &str {
    u.split('/').nth(2).unwrap_or("")
}

const APPLY_PS1: &str = r#"param([string]$Dir, [string]$NewExe, [string]$LogPath)
function WLog([string]$m) { try { Add-Content -Path $LogPath -Value ((Get-Date -Format 'HH:mm:ss') + ' ' + $m) -Encoding UTF8 } catch {} }
try {
  Start-Sleep -Milliseconds 300
  $exe = Join-Path $Dir 'zonekit.exe'
  $old = Join-Path $Dir 'zonekit.exe.old'
  if (Test-Path -LiteralPath $old) { try { Remove-Item -LiteralPath $old -Force -ErrorAction Stop } catch {} }
  Rename-Item -LiteralPath $exe -NewName 'zonekit.exe.old' -Force -ErrorAction Stop
  Copy-Item -LiteralPath $NewExe -Destination $exe -Force -ErrorAction Stop
  WLog 'new zonekit.exe in place'
  $marker = Join-Path $Dir 'zonekit.takeover'
  Set-Content -LiteralPath $marker -Value '' -Encoding ASCII
  Start-Process -FilePath $exe -WorkingDirectory $Dir
  WLog 'started new zonekit'
  Start-Sleep -Seconds 3
  Start-Process -FilePath $exe -ArgumentList '--watchdog' -WorkingDirectory $Dir
  WLog 'started watchdog'
  Start-Sleep -Seconds 4
  try { Remove-Item -LiteralPath $old -Force -ErrorAction SilentlyContinue } catch {}
  WLog 'update done'
} catch {
  WLog ('ERROR ' + $_.Exception.Message)
}
"#;

/// 下载 zip → 解出 zonekit.exe → 拉起隐藏更新脚本替换当前 exe 并重启
pub fn apply(info: &UpdateInfo) -> Result<(), String> {
    let root = std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir())
        .join("zonekit")
        .join("update");
    std::fs::create_dir_all(&root).map_err(|e| format!("mkdir: {e}"))?;
    let zip = root.join(format!("ZoneKit-{}-portable.zip", info.version));
    crate::logln(&format!("[update] downloading {} ({})", info.version, url_host(&info.zip_url)));
    let st = Command::new(curl())
        .args([
            "-sL",
            "--max-time",
            "300",
            "-H",
            "User-Agent: zonekit-updater",
            "-o",
        ])
        .arg(&zip)
        .arg(&info.zip_url)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("curl: {e}"))?;
    if !st.success() {
        return Err(format!("download failed (exit {:?})", st.code()));
    }
    let size = std::fs::metadata(&zip).map(|m| m.len()).unwrap_or(0);
    if size < 200_000 {
        return Err(format!("downloaded zip too small ({size} bytes)"));
    }
    crate::logln(&format!("[update] downloaded {size} bytes -> {}", zip.display()));

    let extract = root.join("new");
    let _ = std::fs::remove_dir_all(&extract);
    std::fs::create_dir_all(&extract).map_err(|e| format!("mkdir new: {e}"))?;
    let new_exe = extract.join("zonekit.exe");
    // 优先用 Windows 自带 tar.exe（bsdtar 支持 zip）
    let sysroot = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let tar = format!("{sysroot}\\System32\\tar.exe");
    let mut extracted = false;
    if std::path::Path::new(&tar).exists() {
        let ok = Command::new(&tar)
            .arg("-xf")
            .arg(&zip)
            .arg("-C")
            .arg(&extract)
            .arg("zonekit.exe")
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        extracted = ok && new_exe.exists();
    }
    if !extracted {
        // 回退 PowerShell Expand-Archive
        let _ = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-WindowStyle",
                "Hidden",
                "-Command",
                "Expand-Archive -LiteralPath $args[0] -DestinationPath $args[1] -Force",
            ])
            .arg(&zip)
            .arg(&extract)
            .creation_flags(CREATE_NO_WINDOW)
            .status();
        extracted = new_exe.exists();
    }
    if !extracted {
        return Err("extract zonekit.exe from zip failed".into());
    }
    let nsize = std::fs::metadata(&new_exe).map(|m| m.len()).unwrap_or(0);
    if nsize < 500_000 {
        return Err(format!("extracted zonekit.exe too small ({nsize} bytes)"));
    }

    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .ok_or_else(|| "cannot resolve exe dir".to_string())?;
    let script = root.join("apply-update.ps1");
    let ulog = root.join("update.log");
    std::fs::write(&script, APPLY_PS1).map_err(|e| format!("write ps1: {e}"))?;
    Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-WindowStyle",
            "Hidden",
            "-File",
        ])
        .arg(&script)
        .arg(&exe_dir)
        .arg(&new_exe)
        .arg(&ulog)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("spawn updater: {e}"))?;
    crate::logln(&format!(
        "[update] updater started (dir={} new={})",
        exe_dir.display(),
        new_exe.display()
    ));
    Ok(())
}

/// 后台线程：周期性检查并应用更新
pub fn spawn() {
    std::thread::spawn(|| {
        // 启动后先等一会，让钩子/画布稳定
        std::thread::sleep(Duration::from_secs(25));
        loop {
            let cfg = crate::config::Config::load(&crate::config_path());
            let hours = cfg.update.check_interval_hours.clamp(1, 168) as u64;
            if cfg.update.enabled {
                crate::logln("[update] checking latest release");
                match check_once() {
                    Ok(Some(info)) => {
                        crate::logln(&format!("[update] new version v{} available, applying", info.version));
                        if let Err(e) = apply(&info) {
                            crate::logln(&format!("[update] apply failed: {e}"));
                        } else {
                            // 等新实例接管、本进程被杀
                            std::thread::sleep(Duration::from_secs(120));
                            return;
                        }
                    }
                    Ok(None) => crate::logln(&format!(
                        "[update] up to date (v{})",
                        env!("CARGO_PKG_VERSION")
                    )),
                    Err(e) => crate::logln(&format!("[update] check failed: {e}")),
                }
            }
            std::thread::sleep(Duration::from_secs(hours * 3600));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::is_newer;

    #[test]
    fn version_compare() {
        assert!(is_newer("v0.3.9", "0.3.8"));
        assert!(is_newer("0.4.0", "0.3.9"));
        assert!(is_newer("v1.0.0", "0.9.9"));
        assert!(!is_newer("v0.3.8", "0.3.8"));
        assert!(!is_newer("v0.3.8", "0.3.9"));
        assert!(!is_newer("0.3.8-beta", "0.3.8"));
    }
}
