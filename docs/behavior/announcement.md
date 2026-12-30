# 公告与作者媒体入口

## 公告数据（本地兜底 + 远程在线同步）

公告支持**远程在线下发（无需发新安装包）**，并与本地内置兜底数据无缝合并：

- **远端数据源**：仓库根目录 `announcements.json`（`schemaVersion: 1`），由 Rust 侧 `fgm-infra::updates::AnnouncementFetcher` 通过 `UpdateSource::announcement_urls()` 并发竞速拉取（GitHub Raw + 3 条国内镜像），FFI 暴露为只读命令 `announcements.fetch`。
- **缓存与零冷启动阻塞**：
  - Rust 侧磁盘缓存位于 `state/announcements-cache.json`，新鲜缓存 TTL 为 **15 分钟**；离线或拉取失败时自动回退到过期缓存（`stale-cache`）或空列表（`offline`），绝不阻塞启动或弹出错误提示。
  - 前端 `ui-electron/renderer/announcement-store.js` 同时在 `localStorage` 保留上次远程同步结果，启动 `400ms` 时先零耗时渲染顶栏，随后与 `update.check` 并行异步同步远程公告；若有新公告或内容变化，自动原地刷新顶栏并在确认无新安装包更新且无其他弹窗时自动弹出一次。
  - 合并规则：按 `id` 合并（同 `id` 远程覆盖内置；远程条目带 `"hidden": true` 可下线隐藏对应旧公告），按 `publishedAt` 倒序排列（同日保留远程优先顺序）。
- **本地兜底**：`ui-electron/renderer/announcement-store.js` 的 `BUILTIN_ANNOUNCEMENTS` 数组；渲染与弹窗逻辑位于 `ui-electron/renderer/announcement.js`。

字段：

| 字段 | 说明 |
|---|---|
| `id` | 公告唯一 ID（必填，`<= 128` 字符）。修改 ID 视为新公告，会重新弹一次 |
| `version` / `publishedAt` | 弹窗徽标显示的版本（可选）与日期（`YYYY-MM-DD` 或 `YYYY-MM-DDTHH:MM`） |
| `minVersion` / `maxVersion` | 可选版本范围定向过滤（闭区间），例如只向 `<= 2.7.7` 的旧版用户下发提醒 |
| `hidden` | 可选布尔值；设为 `true` 时在客户端隐藏同 `id` 的历史内置公告 |
| `title` / `summary` | 标题（必填）与摘要；字符串或 `{ zh, en }`（单语言可直接写中文字符串） |
| `sections` | 正文段落，支持 `heading`、`body`、`bullets`，均支持字符串或 `{ zh, en }` |
| `images` | 可选配图，`src` 仅允许 `announcement/` 下的安全文件名；`layout` 为 `wide` 或 `portrait`；支持 `alt`、`caption` |
| `links` | 可选外链按钮，严格只接受 `https://`，点击交给系统浏览器 |

正文和摘要支持 `**重点内容**` 简单加粗标记；渲染时先转义 HTML，再只替换成 `<strong>`。

## 公告栏与时间线

- 顶栏下方保留公告入口，默认展开完整公告栏；用户点击右上角收起后，展开/收起状态按当前公告 ID 记忆，下次启动仍为收起。新公告 ID 默认重新展开。
- 展开的公告栏显示最新公告的日期、标题、摘要和“公告时间线”按钮；收起后显示为左侧小喇叭图标（有未读公告时带红点），点击图标可重新展开。
- 点击“公告时间线”打开时间线弹窗：按 `publishedAt` 倒序排列全部公告，左侧竖线 + 节点，最新一条使用强调色节点和“最新”徽标；每条显示发布日期、版本、标题、摘要和“查看详情”。
- 点击时间线条目会在其上打开详情弹窗；关闭详情后回到时间线。历史公告不会被删除，用户可随时回看。
- 公告栏关闭按钮只隐藏本次启动的公告栏（`sessionStorage`），下次启动恢复；不改变“已读”状态。
- 公告日期按当前界面语言格式化（中文 `2026年11月29日`，英文 `Nov 29, 2026`）。

## 自动弹窗时机

1. 启动后先完成内置资产对账。
2. 约 3 秒后执行 `update.check`（非强制）。
3. 检查成功且无新版本时显示公告；检查失败（离线、网络错误、远端暂无 `update.json`）时因为无法安装更新，也按“当前可运行版本”显示；只有明确检测到新版本时不显示。
4. 若此时仍有其它 modal（资产更新、软件更新等）打开，则每秒重试，直到弹层关闭，再显示公告，避免叠加。
5. 安装版更新流程会退出应用；升级完成并重启、再次确认最新后，公告才弹出。

## 只弹一次

- 已读公告 ID 保存在 `config/app.json` 的 `announcementSeen`。
- 自动弹窗只针对最新公告；关闭后写入最新公告 ID。用户从时间线打开旧公告时写入该旧公告 ID，不会误吞尚未看过的最新公告。
- 弹窗关闭方式（确认按钮、右上角、点击遮罩）都视为已读。
- 修改公告 `id` 或在数组里新增一条更新日期的公告会重新弹出；仅改正文不会重复弹出。
- 公告时间线不受已读状态影响，始终展示全部历史。

## 作者媒体账号

- 关于页“作者媒体账号”提供 B 站、抖音两个入口。
- 图标为 `renderer/icons/bilibili.svg`、`renderer/icons/douyin.svg`，来自 Simple Icons 的矢量品牌图形（CC0 1.0），不是手绘；B 站图形使用官方品牌蓝。
- 点击调用 `window.fgm.openUrl`，由系统默认浏览器打开作者主页：
  - B 站：`https://space.bilibili.com/627382426`
  - 抖音：`https://www.douyin.com/user/MS4wLjABAAAA8FdJN02m2c0E7n6Hm-vAdyBus6OxreOePrDWQHucoq7c5pmkVqBzjCu09qdjFN0b`
