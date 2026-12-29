# zonekit —— 自由画布窗口分区（Windows）

Rust 写的 Windows 窗口分区工具：自由比例画布、按住修饰键拖动吸附、Win+方向键切换分区，配置全部可调。

English: [README.en.md](README.en.md)

## 安装

### 方式一：安装器（推荐）
下载 Releases 里的 `ZoneKit-Setup-0.3.20.exe`，双击安装（每用户安装，无需管理员；注册登录自启任务）。

### 方式二：便携包（zip）
1. 解压 `ZoneKit-0.3.20-win-x64-portable.zip`
2. 在**管理员 PowerShell** 里运行：
   ```powershell
   powershell -ExecutionPolicy Bypass -File .\install.ps1
   ```
   脚本会复制到 `%LOCALAPPDATA%\zonekit`、注册两个计划任务（`ZoneKit` 登录自启 + `ZoneKit-Watch` 每分钟守护）并立即启动。
   卸载：`powershell -ExecutionPolicy Bypass -File .\uninstall.ps1`

### 方式三：直接运行
`zonekit.exe` 单文件即可运行（配置/图标放同目录）。`zonekit.exe --open-config` 打开配置。

## 设置界面

托盘图标右键 → **设置…（浏览器）**，或命令行 `zonekit.exe --settings`，会打开内嵌的本地设置页
（只监听 `127.0.0.1` 随机端口，关闭程序即失效）。可调：分区布局（带实时预览）、触发方式、快捷键、
画布颜色/透明度/边框/圆角、阴影、徽章、行为（排除进程、全屏/最大化处理）、渲染后端。
「保存并应用」会备份旧配置为 `config.toml.bak` 并立即重载生效，无需重启。

## 主动更新（一键更新）

- **自动更新默认关闭**（`[update] enabled = false`）；要自动更新时到设置页「更新」卡片手动打开。
- 所有更新相关子进程（`curl.exe` / `tar.exe` / 替换脚本 PowerShell）都以 `CREATE_NO_WINDOW` 启动，
  后台检查或手动一键更新都不会弹命令框。
- 托盘右键菜单 → **一键更新（检查并升级）**：后台查 GitHub 最新 Release → 有新版就下载 portable zip 并替换 exe + 接管重启；结果会有托盘气泡（已是最新 / 正在升级 / 失败原因）。
- 设置页「更新」卡片 → **检查更新**（显示 当前 vX · 最新 vY）与 **一键更新**（`POST /api/update/apply`，后台执行同一套升级流程）。
- 命令行 `zonekit.exe --update-check` 仍可只检查不升级。

## 冲突修复（0.3.14）

- 只有左键起于标题栏/标签条（或已由 zonekit 接管拖动）时，拖动中按右键才被当成触发键吞掉；**普通内容区里的左键+右键不再拦截**（不再和截图等工具抢右键）。
- 截图浮层 / 桌面浮层（`WS_EX_LAYERED / TRANSPARENT / NOACTIVATE`，或置顶工具窗）不再作为拖动或标签条目标。
- 顶部 42px 条带只在窗口带 `WS_CAPTION` 时才视为标签条，避免无边框的全屏选区/截图浮层被拖走。

## 右键触发的双保险

右键「触发键」不再只依赖低级鼠标钩子记的状态：`trigger_down()` / 画布边沿判断 / 标签条拖拽接管同时读
`GetAsyncKeyState(VK_RBUTTON)`（与 Alt 等触发键同一来源）。RDP 里拖动窗口途中按右键时，即使钩子没收到右键按下，
也会通过物理键状态武装画布；浏览器标签拖拽已交还（HANDED）时也由 tick 轮询触发键：
还没撕出 → Esc 取消并接管原窗口；已撕出成新窗口 → 不发 Esc（避免回并），只显示画布并在松手时吸附新窗口。
作为触发键的右键按下/抬起都会吞掉，拖动结束不会补弹页面右键菜单。
`getattr` verbose 日志会打 `[hook] RDOWN ... inj= ldown= handed=` 方便排查。

## 自动更新

**默认关闭**（`[update] enabled = false`，设置页「更新」卡片可手动打开，并可调 `check_interval_hours`，默认 6 小时）：
程序启动约 25 秒后查一次 GitHub 最新 Release（`api.github.com/repos/liusm640/zonekit/releases/latest`），之后按间隔复查。
发现版本号比当前新 → 下载便携包 zip → `tar.exe` 解出 `zonekit.exe` → 隐藏 PowerShell 脚本把正在运行的 exe 改名、放上新 exe、
写 `zonekit.takeover` 标记并拉起新实例（新实例接管并结束旧进程），再重新拉起 `--watchdog` 守护。
日志：`zonekit.log` 里的 `[update] ...` 以及 `%LOCALAPPDATA%\zonekit\update\update.log`。
检查/下载用系统自带 `curl.exe`，失败下次重试；所有更新子进程都用 `CREATE_NO_WINDOW` 启动，不弹命令框。要自动更新时到设置页「更新」里打开开关。
`zonekit.exe --update-check` 可手动检查一次；托盘「检查更新」仍打开 Releases 页面。

## 画布与分区按工作区（不含任务栏）

分区比例 0..1 按**显示器工作区**（`rcWork`，任务栏以外）换算：0%-100% 的分区吸附后窗口贴着任务栏上沿、铺满任务栏上方的
整块区域——**不把底部任务栏算进分区**，窗口不会被任务栏盖住。画布叠层也按工作区渲染（铺满任务栏以外的整个屏幕）。

**二次右键关闭画布**：拖动中画布显示后，再按一次右键（或再次按触发键 Alt / Shift）= 关闭画布并取消本次吸附
（松手停在当前位置）；再按一次又显示。托盘/设置页的 3 秒预览画布按右键也会立即关闭。

## 设置页预览 / 吸附无缝隙

- 设置页的实时预览按**真实显示器比例**（`/api/screen`）绘制，分区的填充从边缘到边缘铺满、边框向内收半个线宽，
  0..1 的分区在预览里也是满的（不再有 1px 内缩/相邻分区之间的缝）。
- 「预览画布」改为高亮面积最大的分区（通常就是 0..1 的 full），桌面预览整屏都有画布。
- `snap_to` 在 2px 内再按实测偏差微调一次，消掉屏幕边缘 1-2px 的细缝。

## 浏览器标签 / 自绘标题栏拖动

Chrome / Edge / Electron 等自绘标题栏窗口，标题栏上画的是「标签」。只要配置了触发键（`trigger.key` 不是 `none`，或 `trigger.right_click_too = true`），
ZoneKit 会盯着**标签条（窗口顶部 ≈42px × DPI 且命中 `HTCLIENT`）上的左键按下**：

- **左键拖标签、全程不按触发键 → 浏览器原生标签拖拽**（拖动排序、撕下成新窗口照常可用）。
  移动超过很小的阈值后，ZoneKit 把这次按下交还给浏览器：在**最初按下的标签位置**补一个左键按下、再把光标移回当前
  位置（快速拖动时当前光标可能已离开标签条，按当前位置补发会导致“拖不动标签”），之后由浏览器自己拖到松手。
- **拖动途中按下触发键**（右键 / Alt / Shift，含交还之前就按下）→ ZoneKit 先给浏览器窗口 Post `Esc` 取消它的标签拖拽
  （标签会回到原窗口，Edge 实测有效），再接管为自定义窗口拖动（`SetWindowPos` 跟随光标），画布显示、松手吸附。
  触发键在左键按下时就已按住 → 直接自定义拖动（不会交还浏览器）。
- **标签已经撕出成独立新窗口后再按触发键**（右键 / Alt / Shift）→ 不再给新窗口发 `Esc`（Edge/Chrome 收到 `Esc`
  会把刚撕出的标签页收回原窗口，导致“浏览器又恢复了”）；保持浏览器原生拖拽新窗口，ZoneKit 只显示画布，
  松手时把新窗口吸附到选区（原窗口不动、标签不合并）。触发键的右键按下/抬起都已吞掉，不弹菜单。
- **只点击标签不拖动**：补发一次普通左键点击，标签照常切换（`behavior.tab_handover_px`，默认 10px：移动小于它算点击，不会误触发拖动）。
- **右键触发**（`trigger.key = "right_click"` 或 `right_click_too = true`）：按住右键拖标签条 / 标题栏 → 移动窗口并吸附；
  只按右键不移动时，抬起后补发一次右键点击，标签右键菜单照常弹出（拖动中不弹菜单）。
- 最大化窗口会先还原，再按比例跟随（与系统拖标题栏一致）；标准标题栏（`HTCAPTION`）仍走系统原生拖动。

## 使用

| 操作 | 行为 |
|---|---|
| 按住 **Shift** 拖动窗口（或按住右键拖动） | 显示画布，鼠标最近中心的分区高亮，松手吸附 |
| **Win + ← / →** | 窗口移到左/右方向最近的分区 |
| 托盘图标（通知区 `^` 里）右键 | 打开配置 / 重载配置 / 预览画布 / 退出 |

配置：`%LOCALAPPDATA%\zonekit\config.toml`（`[[zones]]` 用 0..1 比例，换分辨率自动适配；触发键在 `[trigger] key`，默认配置是 `shift`，可改 `alt`/`ctrl`/`right_click`）。
每显示器独立布局：可选 `[monitor_layouts]`，键为设备名（`"DISPLAY1"` / `"\\.\DISPLAY1"`）或 `"default"`，值为 `[[zones]]` 同款内联表数组。
日志超过 2 MiB 自动轮转为 `zonekit.log.1`；崩溃会在同目录生成 `crash-<ts>.dmp`（minidump）。
日志：`%LOCALAPPDATA%\zonekit\zonekit.log`。

## 开发

```bash
cargo build --release          # 需要 Rust stable（GNU 或 MSVC 工具链）
cargo build --release --features gpu   # Direct2D 探测（渲染仍走 CPU，见 ROADMAP）
```

待办与优化清单见 [ROADMAP.md](ROADMAP.md)。

---

# zonekit (Rust) —— 自由画布窗口分区

Rust 重写版：自由画布分区 + Alt 拖动吸附 + Win+方向键，替代原先依赖 Tools3000 的 Python 侧车。
**不依赖 Tools3000 / uTools**，配置与布局完全自有。

---

## 1. 实施计划与完成情况

| 里程碑 | 内容 | 状态 |
|---|---|---|
| M0 环境 | e450 装 Rust 1.100.1（GNU 工具链），hello 编译运行通过 | ✅ |
| M1 骨架 | 配置加载（TOML）、自由画布比例换算、多分辨率/多 DPI | ✅ |
| M2 画布 | tiny-skia 渲染 + WS_EX_LAYERED + UpdateLayeredWindow + 底图/命中块缓存 | ✅ |
| M3 吸附 | DWM 可见边界补偿、鼠标最近中心、排除应用、全屏/最大化禁用 | ✅ |
| M4 快捷键 | Win+方向键（低级键盘钩子，吞键阻止 Aero Snap） | ✅ 代码就绪 |
| M5 实测 | e450 交互会话真机：布局/渲染/耗时（见 §6） | ✅ |
| M6 交付 | 源码 + 配置 + 文档 + release 二进制 | ✅ |
| GPU 后端 | Direct2D 光栅化分区形状（`backend = "gpu"`），失败自动回退 CPU | ✅ |

所有编译与运行测试**只在 e450 上做**（`C:\Users\liusm\zonekit`），未在本机运行。

---

## 2. 架构

```
src/main.rs     入口、消息循环、鼠标/键盘钩子、tick 状态机
src/config.rs   TOML 配置 + 颜色解析 + 默认值/校验
src/zones.rs    比例 → 像素、显示器枚举、最近中心、方向邻居、全屏判定
src/canvas.rs   分层窗口 + tiny-skia 渲染 + 底图/命中块缓存 + BGRA 上屏
src/snap.rs     DWM 可见边界、SetWindowPos 吸附、候选窗口判定
src/win.rs      最小 Win32 FFI（不引 windows crate，dwmapi/shcore 走 GetProcAddress）
src/gpu.rs      Direct2D 能力探测（feature `gpu`）
```

关键设计（都是 Python 版踩过的坑）：

| 问题 | 这里的做法 |
|---|---|
| 整屏每帧重绘 → 卡 | 底图只画一次；命中切换只「恢复旧块 + 覆盖新块」，实测 **2.6µs** |
| 钩子回调阻塞 → 系统鼠标卡 | 钩子只写原子变量；所有绘制在 tick/主线程，命中切换 <0.01ms |
| 窗口四周留缝 | 吸附用 `DwmGetWindowAttribute(EXTENDED_FRAME_BOUNDS)` 补偿不可见边框 |
| 相邻窗口之间有缝 | `overlap_px = 1`：每个分区向右下各扩 1px，相邻重叠 1px |
| 颜色通道错（蓝变橙） | tiny-skia 出 RGBA，写 DIB 前统一换 BGRA |
| 字体缺失 | 配置路径 → JetBrains → Segoe UI Semibold → 雅黑 → Arial 依次回退 |

---

## 3. 配置（`config.toml`，全部可调）

```toml
[canvas]
gap = 0.0                  # 分区之间留缝
overlap_px = 1.0           # 相邻分区向外扩（消缝）
opacity = 0.08             # 未命中填充不透明度
active_opacity = 0.14      # 命中填充不透明度
fill_color = "#3B82F6"
active_fill_color = "#22C55E"
radius = 0.0               # 圆角，0=直角
border_width = 1.0         # 未命中边框
border_color = "#FFFFFFB4" # 支持 #RRGGBBAA
active_border_width = 2.0
active_border_color = "#22C55E"

[canvas.shadow]            # 阴影（多层外扩模拟柔和）
enabled = false
color = "#00000066"
blur = 8.0
offset_x = 0.0
offset_y = 2.0

[badge]
show = true
size = 60.0                # 直径（按显示器 DPI 缩放）
font_path = "C:/Windows/Fonts/JetBrainsMono-Bold.ttf"
font_size = 36.0
active_font_size = 38.0
background = "#3B82F6"
active_background = "#22C55E"
text_color = "#FFFFFF"

[trigger]
key = "alt"                # alt | ctrl | shift | right_click | none

[hotkeys]
enabled = true
horizontal = true          # Win+左/右：在 zone 间横向切换
vertical = false           # Win+上/下：true 则纵向切换，false 交给系统

[behavior]
drag_threshold = 6
redraw_debounce_ms = 60
disable_when_fullscreen = true    # 目标窗口全屏 → 整段不接管
disable_when_maximized = true     # 目标窗口最大化 → 不接管
exclude_procs = ["mstsc.exe", "vmware.exe", "cs2.exe", "dota2.exe"]

[renderer]
backend = "cpu"            # cpu | gpu（见 §7）

# 自由画布：任意数量、可重叠，坐标是 0..1 的相对比例
[[zones]]
name = "left-half"
x = 0.0
y = 0.0
w = 0.5
h = 1.0
# …… 其余分区同理
```

**多分辨率**：`x/y/w/h` 全是比例，按**显示器工作区**（`rcWork`，不含任务栏）换算——0..1 就是任务栏上方整块屏幕；画布也铺满该工作区。换分辨率/换 RDP 窗口大小都自动成立（`WM_DISPLAYCHANGE` 触发重算）。

---

## 3.5 RDP / 分辨率变化

`WM_DISPLAYCHANGE` / `WM_SETTINGCHANGE` / `WM_DPICHANGED` 到达后**延迟 800ms** 再重载：
RDP 连接、窗口尺寸变化、缩放切换会连续来几条消息，立刻重建会在抖动期反复分配 26MB 缓冲。
800ms 后统一 invalidate + 重新枚举显示器 + 预热底图，日志会记 `layout reloaded after display change`。

## 3.55 整屏兜底分区不参与最近中心

如果画布里有一个铺满全屏的 `full`（0..1），它的中心正好是屏幕正中，任何拖到中间的操作都会算出"它最近"，
结果永远吸成整屏——看起来就是"没应用分区"。处理方式是给它一个**中心触发区**：只有鼠标进到「屏幕中心 ± `huge_zone_center_radius` × 短边」这个圆里，
full 才会被选中；圆外一律听具体分区的。默认 0.52（3440×1392 屏 ≈ 724px 半径）。

```toml
[canvas]
huge_zone_ratio = 0.9           # 面积占比 ≥ 它算兜底分区
huge_zone_center_radius = 0.52  # 兜底分区的触发圆半径（× 屏幕短边）
```

想更容易触发 full 就把半径调大（0.7 几乎半个屏），不想要 full 响应就调 0.05。
想彻底不要 full，把它从 `[[zones]]` 删掉；最大化用 Win+↑。

## 3.58 自绘窗口的「装饰层」陷阱

企业微信这类应用把标题栏做成**独立的 popup 窗口**（`TitleBarWindow`，owner 指向真窗口 `WeWorkWindow`），
还有一层 `PerryShadowWnd` 阴影窗。点到标题栏时 `WindowFromPoint` 命中的是这个 28px 高的 popup，
`GetAncestor(GA_ROOT)` 只会返回它自己——于是"吸附"只移动了标题栏，内容窗口纹丝不动。

现在 `root_from_point` 会：`GA_ROOT` 之后，若窗口是 **WS_POPUP + (TOOLWINDOW|NOACTIVATE)**，
沿 `GW_OWNER` 上溯到真窗口（最多 4 层）。实测修复后：

```
[drag] start hwnd=0x3110e class=WeWorkWindow   ← 之前是 0x50908 TitleBarWindow
wxwork (1888,333) → (1147,0) 整体吸附
```

## 3.56 会话策略（RDP 断开不退出）

`WTSQuerySessionInformation(WTSConnectState)` 分级处理：

| state | 含义 | 处理 |
|---|---|---|
| 0 | Active | 正常 |
| 4 | **Disconnected（RDP 断开）** | **继续常驻**，日志记一次 `session disconnected，继续常驻`；重连还是同一会话，钩子继续有效 |
| 5 / 8 | Idle / Down（会话真的要没了） | 连续 3 次（15 秒）后退出 |

早先版本把 state=4 也当成"会话失效"直接退出，导致 RDP 一断开程序就消失，看起来像"挂了"。

⚠️ 只有切到**另一个会话**（比如 RDP 断开后到本机 console 登录）才需要在新会话重新启动；
Startup 快捷方式负责登录时自动拉起。

## 3.57 RDP 连接后画布不更新（已修）

两个原因叠加：

1. 消息窗口原来是 **message-only（HWND_MESSAGE）**，而 `WM_DISPLAYCHANGE` 只广播给**顶层窗口**，
   所以 RDP 连接/分辨率变化时我们根本收不到通知；
2. 只靠消息也不稳（RDP 重连会连发几条、时机抖动）。

现在双保险：

- 消息窗口改成 **普通隐藏顶层窗口**（`WS_POPUP + WS_EX_TOOLWINDOW`，从不 Show），能收广播；
- tick 里**每 2 秒比对显示器签名**（device + work rect + dpi 的哈希），一变就排一次重载；
- 两路都走 **400–800ms 防抖**，然后 `invalidate → 重新枚举 → 重铺底图`。

日志会写 `[app] monitor signature changed -> reload in 400ms` 与 `[app] layout reloaded after display change`。

## 3.6 为什么有时候"没反应"

工具会在**没接管**的原因写一行 `[miss]`，方便定位：

| 日志 | 含义 |
|---|---|
| `[miss] down ... class=Shell_TrayWnd` | 点在任务栏 / 桌面 / 被排除的进程 |
| `[miss] down ... class=... proc=...` | 该窗口被 `exclude_procs` 或工具窗口规则排除 |
| `[miss] 拖了但没检测到触发键` | 拖动发生但 Alt 没被系统送到（外部键盘映射/干扰） |
| `[miss] 吸附失败 zone=N proc=xxx` | 窗口**拒绝**改变位置/尺寸（企业微信这类自绘窗常见），已自动做「先改尺寸再改位置 + FRAMECHANGED」三次尝试 |

若**完全没有** `[miss]` 也没有 `[app]` 行，说明鼠标事件没到钩子（输入被其他软件拦截）。

## 4. 交互

| 操作 | 行为 |
|---|---|
| 按住触发键（Alt）+ 拖动窗口 | 显示画布，鼠标中心最近的 zone 高亮；松手吸附 |
| 松手顺序 | 先松触发键再松鼠标（600ms 内）也吸 |
| Win + ← / → | 当前窗口移到左/右方向上最近的 zone（吞键，不触发系统 Aero Snap） |
| Win + ↑ / ↓ | `hotkeys.vertical = true` 时才接管；默认交给系统最大化/还原 |
| 目标窗口全屏 | 默认完全不接管（`disable_when_fullscreen`） |

快捷键逻辑对齐 FancyZones 的「Move to next/previous zone」：按 zone 中心在方向上的投影挑选，无同向候选时从反侧绕回。

---

## 4.5 托盘图标

exe 同目录放 `zonekit.ico` 就会用它（多尺寸 16–256，深底 + 四分区 + 绿色命中块）；缺失时回退系统默认图标。
换图标只需替换这个文件后重启。

Windows 10/11 默认把新图标折叠到通知区的 `^` 里；想常显：
设置 → 个性化 → 任务栏 → 选择哪些图标显示在任务栏上 → zonekit 打开。

注意：本程序没有主窗口，所以**任务栏上不会有按钮**，只有通知区图标。

## 5. 配置入口（三种）

| 方式 | 操作 |
|---|---|
| 托盘图标 | 任务栏通知区（Win10 默认折叠在 `^` 里）右键 → 打开配置 / 重载配置 / 预览画布 / 退出 |
| 快捷方式 | `zonekit-设置.lnk`（运行 `zonekit.exe --open-config`，用记事本打开 config.toml） |
| 命令行 | `zonekit.exe --open-config` |

改完配置：
- 点托盘菜单「重载配置」立即生效（不用重启）；
- 或 `taskkill /f /im zonekit.exe` 后重新启动。

`.toml` 在系统里没有默认关联，所以工具内部固定用记事本打开（不依赖文件关联）。

## 6. 构建 / 运行

```cmd
:: e450 上已装好 rustup（GNU 工具链）
cd C:\Users\liusm\zonekit
cargo build --release
target\release\zonekit.exe            :: 常驻（无窗口，托盘不可见）
target\release\zonekit.exe --check    :: 打印显示器 / zones（排查布局）
target\release\zonekit.exe --selftest 3   :: 渲染自检 + 显示画布 3 秒
target\release\zonekit.exe --gpu-probe    :: 探测 Direct2D（需 --features gpu）
```

体积：release **975 KB**，零运行时依赖（只有系统 DLL）。

---

## 7. 实测（e450 + 本机）

```
[selftest] \\.\DISPLAY1 work=(0,0,1920,1040) dpi=96
[selftest] zone 1 = (0,0,961,1040)     zone 2 = (960,0,1920,1040)   ← 重叠 1px
[selftest] zone 3 = (0,0,641,1040)     zone 4 = (640,0,1920,1040)   ← 重叠 1px
[selftest] warm = 123.5ms      ← 底图（含徽章/字体光栅化），仅启动一次
[selftest] first show = 85.8ms ← 首次上屏（含 DIB 创建）
[selftest] hit switch = 2.6µs  ← 命中切换（旧块恢复 + 新块覆盖）
[selftest] badge_draw_calls = 5
```

截图核对：4 个 60px 圆形编号徽章、命中块绿框 2px + 绿底、其余 1px 白边、相邻分区无缝、文字精确居中。

本机（3440×1392）：`warm = 26.1ms`、`first show = 20.1ms`、`hit switch = 900ns`。

### 本机首测踩到并已修掉的两个硬坑

1. **`MSG` 结构少了 Win8+ 的 `lPrivate` 字段**（40 vs 48 字节）→ `GetMessageW` 写越界、
   `DispatchMessageW` 派发失效；补上后消息循环正常。
2. **message-only 窗口收不到 `WM_TIMER`** → 定时器根本不触发 tick，表现为「按 Alt 完全没反应」。
   改成 `PeekMessage` + 固定 16ms 节拍的主循环后，tick 稳定运行。

---

## 8. GPU 渲染

`renderer.backend = "gpu"`（默认）时，分区形状（填充 + 边框）由 **Direct2D**（`ID2D1DCRenderTarget`，绑到分层窗口的 DIB 内存 DC）光栅化，读回像素后叠加文字徽章上屏；`cpu` 走 tiny-skia。
GPU 不可用、构建时未启用 `gpu` feature、或开启阴影时自动回退 CPU。默认构建已包含 `gpu` feature（`Cargo.toml` 的 `default = ["gpu"]`）。
`zonekit.exe --gpu-probe` 可查看 Direct2D 是否可用；`--selftest N --dump out.png` 可导出底图做对比。

## 9. 已知限制

1. Win+方向键与吸附的**端到端交互**未在 e450 用真实键鼠回归（避免模拟输入干扰你正在用的会话），逻辑与几何已用 `--check`/`--selftest` 验证；
2. 多显示器按「鼠标所在显示器」取布局；可用 `[monitor_layouts]` 按设备名配独立布局；
3. `focus` 类模板不涉及（本工具只用自由画布）；
4. 全屏判定按「窗口矩形 == 显示器物理边界 ±2px」，个别无边框全屏程序可能被误判为全屏而禁用（可用 `disable_when_fullscreen = false` 关掉）。

---

## 10. 文件

```
Cargo.toml  config.toml
src/main.rs  src/config.rs  src/zones.rs  src/canvas.rs  src/snap.rs  src/win.rs  src/gpu.rs
target/release/zonekit.exe   (975 KB)
```
