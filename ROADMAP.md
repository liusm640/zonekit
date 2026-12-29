# zonekit 路线图 / 状态（v0.3.20）

## 已完成（0.3.20）
- [x] **标签拖拽接手加固（快速拖不动修复）**：handover 补发 LEFTDOWN 时先在**原按下点**（LDOWN_POS）绝对移动鼠标并按下，再绝对移回用户当前光标位置；解决快速拖动（光标已离开标签条/窗口）时按当前位置补发浏览器不启动原生标签拖拽的问题
- [x] **验证**：N100 真实交互会话快速拖标签（同一 tick 内光标已到页面区）撕出成两窗；S1 撕出后右键触发、S2 未撕出右键、S3 普通拖拽、S4 `--update-check` 回归全过；`cargo test --release` 11 项通过

## 已完成（0.3.19）
- [x] **自动更新默认关闭 + 更新静默**：`[update] enabled` 默认 `false`（出厂 config.toml 同步）；`fetch_latest` / 下载 / `tar` 解包 / PowerShell 替换全部 `CREATE_NO_WINDOW`，不再闪黑框
- [x] **撕出标签后右键触发不回并**：HANDED 拖标签若已撕出成新窗口（前台/光标下为同进程新窗口），触发键不再发 Esc，保留浏览器原生拖拽新窗口，ZoneKit 只显示画布并在松手时吸附新窗口；未撕出仍走 Esc + 原窗口自定义拖动
- [x] **触发键右键抬起吞掉**：作为触发键的 RDOWN 配套 RUP 一并吞掉，避免 DefWindowProc 由 WM_RBUTTONUP 合成 WM_CONTEXTMENU 导致松手弹页面右键菜单
- [x] **验证**：N100 真实交互会话（1920x1080 Edge 测试窗）自动拖标签撕出 → 右键触发 → 两窗保留、新窗吸附 zone 3、旧窗不动、无右键菜单；`cargo test --release` 11 项通过

## 已完成（0.1.0 / 0.2.0）
- [x] **真正的安装器**：Inno Setup `packaging/zonekit.iss`，GitHub Actions 自动构建 `ZoneKit-Setup-<ver>.exe`
- [x] **GitHub Release**：打 `v*` tag 自动构建并发布（MSVC 工具链 + Inno Setup）
- [x] **单元测试**：`cargo test` 8 项（zones 几何 / pick_nearest / neighbor / config 解析 / sanitize / monitor_layouts）
- [x] **崩溃 minidump**：`SetUnhandledExceptionFilter` → `dbghelp!MiniDumpWriteDump` 到 `%LOCALAPPDATA%\zonekit\crash-<ts>.dmp`
- [x] **日志轮转**：`zonekit.log` 超过 2 MiB 归档为 `zonekit.log.1`
- [x] **多显示器独立布局**：`[monitor_layouts]` 按设备名给每台显示器独立 `[[zones]]`（"default" 兜底）
- [x] **管理员窗口（UIPI）**：`install.ps1 -Elevated` 以最高权限注册计划任务（RunLevel Highest）
- [x] **检查更新入口**：托盘菜单 → 打开 Releases 页面（https://github.com/liusm640/zonekit/releases/latest）
- [x] **英文 README**（README.en.md）

## 已完成（0.3.0）
- [x] **设置界面**：内嵌本地 Web 设置页（`127.0.0.1` 随机端口），分区实时预览、全部配置项、保存即重载（备份 `config.toml.bak`）；托盘「设置…」/ `--settings`
- [x] **GPU 渲染**：Direct2D（`ID2D1DCRenderTarget`）光栅化分区形状，默认构建含 `gpu` feature、默认 `backend = "gpu"`，不可用/阴影时自动回退 CPU
- [x] **升级接管（0.3.1）**：同目录放 `zonekit.takeover` 标记后重启，新实例会结束旧实例并接管（watchdog 见到标记也会拉起主实例）；无需手动杀旧进程

## 已完成（0.3.2）
- [x] **浏览器标签拖拽兼容**：触发键按住时点在标签上，吞掉按下并改为自定义拖动（SetWindowPos 跟随光标），松手吸附；点击不丢（补发点击）；最大化窗口先还原按比例跟随

## 已完成（0.3.3）
- [x] **右键触发拖动**：`right_click` / `right_click_too` 下按住右键拖动标题栏或浏览器标签条即可移动窗口并吸附（之前右键只能当「按住修饰键」配左键）
- [x] **右键菜单不丢**：右键落在标题栏/标签条时按下被吞掉，若没移动，抬起后补发一次右键点击，标签上下文菜单照常弹出；拖动结束不弹菜单
- [x] 测试在 N100 上做（真实交互会话）：右键拖标签 → 吸附 zone 3；右键单击 → 上下文菜单弹出；Shift+左键拖标签 / 单击标签回归通过

## 已完成（0.3.4）
- [x] **标签条左键按下由 ZoneKit 接管**：左键按住拖动标签 = 拖动窗口（光标跟随）；拖动途中按触发键（Alt/Shift/右键）→ 画布显示、松手吸附；全程无触发键 → 自由移动窗口（与拖标题栏一致）
- [x] **点击不丢**：只点击标签不拖动 → 补发左键点击，标签切换正常
- [x] 右键触发拖动 / 右键菜单补发（0.3.3）保留；左键按住期间按下右键只当触发键（不再误触发「右键点击补发」）
- [x] 说明：接管后浏览器原生标签拖拽（排序/撕下）不再触发；`trigger.key="none"` 且 `right_click_too=false` 时不接管
- [x] N100 交互会话实测：点击标签切换（窗口标题 ZKA ↔ 新建标签页）；无触发键左键拖标签 → 窗口自由移动不吸附；左键拖标签 + 右键 → 吸附 zone 3，标签数不变（未撕下）

## 已完成（0.3.5）
- [x] **恢复浏览器原生标签拖拽**：左键拖标签条且不按触发键时，移动超过阈值后把左键按下交还给浏览器（tick 补发 LEFTDOWN），拖动排序 / 撕下成新窗口照常工作
- [x] **拖动途中触发的接管**：交还后浏览器正在做标签拖拽时按下触发键（右键/Alt/Shift），给浏览器窗口 Post Esc 取消标签拖拽（标签回到原窗口），再从最初按下的位置接管为窗口拖动 → 画布 + 松手吸附
- [x] 触发键在按下左键时已按住 → 仍是直接自定义拖动；点击标签仍补发点击切换；右键拖标签/右键菜单保持
- [x] N100 交互会话实测：无触发键撕标签 → 生成 `ZKA` 新窗口、原窗口剩 2 个标签（原生撕出窗口恢复）；左键拖标签 6 步交还后按右键 → Esc 取消（窗口数不变、3 个标签）+ 吸附 zone 3；左键按下即按右键 → 吸附 zone 3

## 已完成（0.3.6）
- [x] **画布与分区改按整块显示器（rcMonitor）换算**：0%-100% 的分区 = 真全屏（含任务栏区域），不再停在"工作区"（去掉任务栏 48px）；全部分区（含每显示器布局）、Win+方向、预览、画布都统一按物理范围
- [x] **画布铺满全屏**：画布层尺寸=整块显示器（如 1920×1080，而非 1920×1032），显示时置顶到 topmost 顶部，盖过任务栏
- [x] **二次右键关闭画布**：拖动中画布显示后，再按一次右键（或再次按触发键）= 关闭画布并取消本次吸附（松手自由落位）；再按一次又显示。预览状态（托盘/设置页 3 秒预览）下按右键也会立即关闭
- [x] N100 实测：`--check` full=(0,0,1920,1080)，full 分区=(0,0,1920,1080)；拖拽时画布窗口 rect=(0,0,1920,1080) 且可见，截图见竖线贯穿任务栏区域；右键 1 次 visible False → 2 次 True → 3 次 False

## 已完成（0.3.7）
- [x] **设置页预览无内缩**：SVG 预览改为按真实显示器比例（新增 `/api/screen`），分区填充铺到边缘、边框向内收半个线宽（去掉 x+1/-2 的 1px 缝）
- [x] **「预览画布」高亮最大分区**（通常 0..1 full）→ 桌面预览整屏有画布
- [x] **吸附精确微调**：`snap_to` 在 2px 内再按 DWM 可见边框偏差微调一次，去掉边缘 1-2px 细缝
- [x] 实测：本机 150% DPI / 1916×2041，Edge 窗口 `--snap` 整屏 → vr=(0,0,1916,2041) 0 偏差；全屏预览画布覆盖到 y=2040（含任务栏）；设置页预览 0..1 分区铺满

## 已完成（0.3.8）
- [x] **分区/画布不再把底部任务栏算进去**：0.3.6 把基准改到 rcMonitor 后，0..1 的分区延伸到任务栏后面，窗口底部会被任务栏盖住；现改回 **rcWork（工作区）**
- [x] 分区换算、吸附、Win+方向键、画布窗口、`--check`/`--selftest`/`--pick`、设置页预览（`/api/screen`）统一按工作区：`--check` full=(0,0,1916,1969)（任务栏 72px 在外）
- [x] 保留：设置页预览铺满无内缩、预览高亮最大分区、吸附精确微调、二次右键关画布

## 已完成（0.3.9）
- [x] **自动更新（默认开启）**：`[update] enabled = true / check_interval_hours = 6`；启动约 25s 后及每 N 小时查 GitHub 最新 Release（api.github.com，系统 `curl.exe`）
- [x] 有新版本 → 下载便携包 zip → `tar.exe` 解出 `zonekit.exe` → 隐藏 PowerShell 脚本改名替换 exe + `zonekit.takeover` + 拉起新实例 + `--watchdog`（`%LOCALAPPDATA%\zonekit\update\update.log` 记录）
- [x] 设置页新增「更新」卡片：自动更新开关（默认开）+ 检查间隔（1..168 小时）；`--update-check` 手动检查；`--update-apply <zip_url> <ver>` 测试用
- [x] 单测 11 项（新增版本比较、默认开关）

## 已完成（0.3.10）
- [x] **修「点击浏览器标签误触发一次拖动」**：无触发键时，标签条左键移动原本超过 `drag_threshold`(3px) 就交还浏览器做原生标签拖拽，手抖 3px 的点击也会被 Chrome 当成拖动；新增 `behavior.tab_handover_px`（默认 10px），小于它算点击（松手补发点击切换标签），超过才交还浏览器
- [x] 设置页「行为」新增「标签条拖动交还阈值 (px)」；`drag_threshold` 仍用于触发键拖动/窗口拖动

## 已完成（0.3.11）
- [x] **右键触发物理键兜底**：`rmb_state()` = 钩子 `RMOUSE_DOWN` OR `GetAsyncKeyState(VK_RBUTTON)`；用于 `trigger_down()`、`on_move` 边沿、`cfg_trigger_active()`
- [x] **HANDED 标签拖拽接管兜底**：tick 中 `HANDED && trig` → `takeover_from_handed(mx,my)`（不依赖钩子在拖动中收到右键）
- [x] verbose 日志 `[hook] RDOWN (x,y) inj= ldown= handed=` 便于判断 RDP 输入形态
- [x] 本机合成输入回归：左键拖标题栏+右键 → armed/snap zone7 ok；右键拖窗 ok；Edge 标签拖动→1.7s 后右键 → handover→takeover→armed→zone7 ok

## 已完成（0.3.13）
- [x] **回退 0.3.12「鼠标双键双击」触发**（与 Tools3000 仍有兼容问题），恢复 0.3.11 模式：左键按住拖标题栏/标签条时**右键单击**显示画布 → 左键松手吸附 → **右键再次点击**隐藏画布
- [x] 默认配置 `[trigger] key = "alt"`、`right_click_too = true`；右键触发仍走钩子状态 + `GetAsyncKeyState(VK_RBUTTON)` 双保险
- [x] 单测 11 项通过

## 已完成（0.3.14）
- [x] **冲突修复**（另一对话提交，审查通过）：右键吞键收窄为“左键起于标题栏/标签条或已接管拖动”；浮层窗口（Layered/Transparent/NoActivate、置顶工具窗）不作为拖动/标签条目标；顶部 42px 条带仅对带 `WS_CAPTION` 的窗口生效
- [x] **主动更新 / 一键更新**：托盘菜单「一键更新（检查并升级）」（气泡反馈）；设置页「更新」卡片新增 **检查更新** / **一键更新** 按钮（`/api/update/check`、`/api/update/apply`）；`update::fetch_latest` + `update::update_now`
- [x] 单测 11 项通过

## 已完成（0.3.15）
- [x] **顶部识别适配不同软件**：`in_drag_region` 里 `HTCAPTION` 命中即拖动区（不再限 42px 固定带，兼容各种标题栏高度）；HTCLIENT 自绘标题栏/标签条改成「DWM 可见顶 + `behavior.top_band_px`×DPI」判定（原来用 GetWindowRect 顶，含约 11px 不可见边框，150% DPI 下把 Chrome 标签条下半截切掉 → Alt/右键触发在某些软件失灵）
- [x] `top_band_interceptable` 放宽为 `WS_CAPTION || WS_THICKFRAME`（仍排除 layered/transparent/noactivate/置顶工具窗）
- [x] 新配置 `behavior.top_band_px`（默认 42 逻辑像素，12..200 可调；设置页「行为」有入口）

## 已完成（0.3.16）
- [x] **远程桌面客户端（Windows App / msrdc、mstsc，class TscShellContainerClass）不再把 client 顶部 42px×DPI 当标签条**：它的 client 区是远端桌面画面，按 42px 带会把 Windows App 的“顶部”识别范围撑出真实标题栏之外（把远端画面顶部误当顶部带）。现在这类窗口只认原生 `HTCAPTION`（标题栏 0..~28 DIP），不再走 HTCLIENT 顶部带
- [x] 仍然保留 0.3.15 的：HTCAPTION 不限带高；普通窗口 HTCLIENT 顶部带以 DWM 可见顶为界；`behavior.top_band_px` 可调

## 已完成（0.3.17）
- [x] **snap_to 改成严格精确收敛**：每次 SetWindowPos 后重测 DWM 可见边框，只有「可见边框 == zone（0 偏差）」才算成功；去掉旧的「偏差 ≤2px 就认成功 / 修正一枪不验证」——那个会静默留下 1~2px 缝隙（RDP 会话 150% DPI 下底部 2px 缝隙的成因）。做不到精确贴满就如实 `[miss] snap diag`（带实测偏差），不再假装成功
- [x] 实测定位：Windows App (`TscShellContainerClass`) 窗口尺寸被它自己的远端会话分辨率卡死（会话 1916x2041 → 窗口最大 1920x2088；SetWindowPos / MoveWindow / 真实鼠标拖边框 / ShowWindow maximize 全部停在 1920x2088）。所以比左半（1920）更宽的分区（2304/3840）它铺不满，属 Windows App 自身限制，不是吸附算法

## 已完成（0.3.18）
- [x] **修「点一下浏览器标签、随后移动鼠标就把标签拖起来」**：标签条点击回放原来是 LEFTDOWN → 等 45ms → LEFTUP（`pump_synth_click`），这 45ms 里用户正常移动鼠标时浏览器以为左键还按着 → 开始原生标签拖拽。现在左键点击的 down/up 同一拍紧挨着发（右键回放保持不变）

## 待办
- [ ] 吸附动画 / 拖动中的更平滑反馈。
- [ ] 自动更新下载与自替换（现在只打开 Releases 页）。
- [ ] Authenticode 代码签名（可选；需证书）。
- [ ] 更多测试：钩子层/画布渲染的端到端回归。
- [ ] 安装器可选项：是否提权、是否每分钟守护（目前 install.ps1 参数控制）。
