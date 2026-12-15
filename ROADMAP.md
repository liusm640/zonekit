# zonekit 优化 / 待办清单

## 打包与发布（最高优先级）
- [ ] **真正的安装器**：Inno Setup 的 `packaging/zonekit.iss` 已写好，但本机没有 Inno Setup 编译器，
      需要由 GitHub Actions（`release.yml` 里 `choco install innosetup`）或开发机生成
      `ZoneKit-Setup-0.1.0.exe`，作为 Release 附件发布。
- [ ] GitHub Release：打 tag `v0.1.0` 自动构建（MSVC 工具链尚未在本机验证，GNU 工具链是当前验证过的）。
- [ ] 安装器卸载时清理计划任务（`uninstall.ps1` 已覆盖，需在 Setup 上验证一次）。

## 功能 / 体验
- [ ] **设置界面**：现在只有托盘菜单 + 记事本编辑 TOML。做原生设置窗口（滑块调分区、取色器、字号、预览）。
- [ ] **GPU 渲染**：`renderer.backend = "gpu"` 目前等价 cpu；Direct2D 探测可用但绘制没接上。
- [ ] 吸附动画 / 拖动中命中区平滑切换。
- [ ] 多显示器：每个显示器独立分区配置（当前按光标所在显示器应用同一套比例布局）。
- [ ] 排除应用 / 全屏检测的可视化配置。
- [ ] 拖拽阈值、触发键、右键触发器已有配置；可加“按应用设置触发键”。

## 稳定性 / 性能
- [ ] 崩溃转储（`SetUnhandledExceptionFilter` 已记录异常码，未生成 minidump）。
- [ ] 日志轮转（当前 zonekit.log 只追加）。
- [ ] 打包 exe 体积（1.1 MB）与内存（30–90 MB，取决于分辨率/命中块缓存）可再压。
- [ ] RDP 切换/会话切换自动化测试（显示器签名轮询已实现）。

## 权限
- [ ] 以管理员窗口为目标时需要 `/RL HIGHEST` 计划任务或提权（UIPI，err=5）。
- [ ] 安装器可选择提权模式。

## 工程
- [ ] 补 `cargo test` / CI（GitHub Actions：build + clippy + 打包）。
- [ ] 英文 README（当前中文）。
- [ ] 代码签名（Authenticode，可选）。
- [ ] 自动更新检查（GitHub Releases API）。
