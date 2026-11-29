# 设置与封面行为规格

来源：旧版 `ui/settings.js`、`ui/app.js` 的封面/设置部分。
新实现：`Domain/Settings`、`Infrastructure/Settings`、`Infrastructure/Library/SteamCoverService.cs`。

## Rust 迁移状态（Phase 4）

- `fgm-infra/src/settings/`：`AppSettings`、`AppLanguage`、`SettingsStore`。
  - 读取 `config/app.json`；缺失返回默认；损坏隔离为 `app.json.bad`；写入原子替换。
  - 默认 `schemaVersion=4`、`language=system`、`theme=system`、`autoScanOnStartup=false`、`showCovers=true`、`autoInstallReframework=true`、`announcementSeen=""`。
- FFI：`fgm_settings_get_json`、`fgm_settings_set_json`。
- Electron：顶栏语言下拉、主题切换按钮 + 关于页主题三档；语言/主题切换立即生效，其余设置立即保存。
- 测试：`rust/crates/fgm-infra/tests/settings_store.rs`。

## 设置文件

- 位置：`<数据目录>\config\app.json`。
- 字段：`schemaVersion`、`language`、`theme`、`autoScanOnStartup`、`showCovers`、`autoInstallReframework`、`localCoversOnly`、`announcementSeen`。
- 读取失败或 JSON 损坏：隔离为 `app.json.bad`，使用默认值。
- 写入：临时文件 + 原子替换；未知枚举值回退到默认。
- `schemaVersion < 4` 的旧文件把默认 `theme=light` 迁移为 `system` 并写回 `schemaVersion=4`；显式 `light`/`dark` 保留。更早的 language/autoInstallReframework 迁移规则保留。
- `announcementSeen` 保存最近一次已读公告 ID；公告 ID 变化后重新弹出。

默认值：

| 字段 | 默认 |
|---|---|
| language | `system`（跟随 Windows 显示语言：中文 → 简体中文，其他 → English） |
| theme | `system`（跟随 Windows 浅色/暗色；可选 `light` / `dark`） |
| autoScanOnStartup | `false` |
| showCovers | `true` |
| localCoversOnly | `false` |
| autoInstallReframework | `true`（检测到 RE Engine 时随 DLSS5 自动安装 REFramework） |
| announcementSeen | `""`（空字符串表示尚未读过任何公告） |

可选语言值：`system`、`chineseSimplified`、`english`。选择 `system` 时每次启动重新检测系统语言；手动选择中文或 English 后保持该选择。

## 行为

| 编号 | 条件 | 行为 |
|---|---|---|
| SET-001 | 启动主题 | 默认跟随系统浅色/暗色；显式浅色/暗色时固定该主题，系统变化只影响 `system` 模式 |
| SET-002 | 保存设置 | 立即写盘；主题、语言立即应用；页面显示“设置已保存” |
| SET-003 | 自动扫描开启 | 启动加载缓存后执行一次完整扫描；默认关闭 |
| SET-004 | 封面关闭 | 游戏库不解析/下载封面，表格封面列为空 |
| SET-005 | HAGS 快捷入口 | 打开 `ms-settings:display-advancedgraphics-default`（Win11）或 `ms-settings:display-advancedgraphics`（Win10）；不写注册表 |
| SET-006 | 窗口背景 | 使用 `WindowBackdropType=None`；Mica 在本机启动时会导致内容不绘制 |
| SET-007 | 切换语言 | 立即更新已绑定文案；已生成的动态状态在下次刷新/操作后更新 |
| SET-008 | 语言为 `system` | 启动时读取 `CultureInfo.InstalledUICulture`；`zh` 使用简体中文，其他使用 English |

## Steam 封面

| 编号 | 条件 | 行为 |
|---|---|---|
| COVER-001 | 缓存 `<cache>\covers\<appid>_2x.jpg` 或 `<appid>.jpg` 存在且 >1 KB | 直接使用（`_2x` 兼容 C# 版本已有缓存） |
| COVER-002 | 安装目录向上 6 层内找到 `steamapps`；否则用注册表/默认路径定位 Steam | 以定位到的目录为 Steam 根 |
| COVER-003 | `userdata\*\config\grid\<appid>_*` 存在 | 先 `_library_600x900_2x`，再普通竖版/header/hero；同后缀跨用户选最新修改的一张 |
| COVER-004 | 本地无网格封面 | 依次尝试 `appcache\librarycache` 的竖版/header/hero |
| COVER-005 | 本地仍无且 appid 全为数字 | 从 Steam CDN 三个主机依次下载 2x 竖版 → 竖版 → header |
| COVER-006 | 下载内容 <1 KB、>8 MB 或不是 JPEG 魔数 | 丢弃，不写缓存 |
| COVER-007 | 所有封面来源失败 | 提取游戏 EXE 关联图标并缓存为 PNG，作为封面兜底 |
| COVER-008 | 图标也提取失败 | 返回 `null`，界面显示首字母占位 |

## 已知限制

- 只有 Steam 游戏有封面；Epic/WeGame/散装仍为空。
- 语言切换不会重建已经显示的游戏状态文本，需要刷新或重新进入页面。

## Electron/Rust 实现状态（2026-11-22）

- `autoScanOnStartup` 在启动加载设置、缓存和首屏后生效：为 `true` 时延迟约 800ms 调用一次完整 `library.scan`，进度显示在左下角；成功不弹提示，失败仍按错误码提示。默认 `false`。
- `autoInstallReframework` 由部署流程读取；`showCovers=false` 时封面加载直接跳过，卡片显示首字母占位；`language` 沿用现有行为。
- `localCoversOnly=true` 时 `cover` 命令不访问网络：Steam 只读本机缓存/库图片，其他游戏用 EXE 图标。
- 封面完全离线可用范围：Steam 游戏优先读本机缓存与 `appcache/librarycache`、`userdata/*/config/grid`；Epic/Xbox/散装/手动游戏本地只有 EXE 图标。只有本地找不到且网络在线时才访问 Steam 接口/CDN；离线不会发起网络请求。
