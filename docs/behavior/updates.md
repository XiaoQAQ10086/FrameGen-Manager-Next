# 自动更新检查与下载

## Rust 迁移状态（Phase 5）

- `fgm-infra/src/updates/update_checker.rs`：并发竞速全部清单 URL（`download_fast_cancellable`，任一线路率先返回合法 `UpdateManifest` 即取消其余请求并立即返回），解析 `version/notes/pageUrl/installer`；版本比较忽略 `v` 前缀和构建元数据；全部返回 404 时返回 `UpdateNotFound`。
- `fgm-infra/src/updates/update_source.rs`：默认清单地址为 `https://raw.githubusercontent.com/XiaoQAQ10086/FrameGen-Manager-Next/main/update.json`，按 GitHub raw → `ghfast.top` → `gh-proxy.com` → `ghproxy.net` 顺序尝试；GitHub 下载链接自动展开同样的代理线路（代理优先、官方直连兜底）。
- `fgm-infra/src/updates/update_downloader.rs`：按 `installer.urls` 逐条尝试（每条先展开镜像），写入 `%TEMP%\FrameGen-Manager-Next\updates\<version>\<name>.part`；大小和 SHA-256 都匹配才改名为最终文件，失败删除并换下一个镜像。
- `fgm-infra/src/updates/update_launcher.rs`：只接受位于更新临时目录、扩展名 `.exe` 且文件名含 `Setup` 的文件，随后通过 `ProcessLauncher` 分离启动安装包。
- `fgm-infra/src/process/process_launcher.rs`：`launch_detached` 启动安装包；`open_url` 只接受 http/https 并通过 `rundll32 url.dll,FileProtocolHandler` 打开系统浏览器。
- 下载基于 `fgm-infra/src/net` 的 WinHTTP，支持重定向、取消和进度回调。
- `fgm-ffi/src/commands_update.rs`：`fgm_update_check_json`、`fgm_update_download_json`（返回路径与 `portable`）、`fgm_update_install_json`、`fgm_update_open_json`。
- Electron：关于页“检查更新”点击后立即进入禁用加载态（旋转图标 + “检查中...”文案并弹出左下角进度条，防止重复点击），检查完成后弹窗（`force: true`）或提示已是最新；打开更新弹窗显示当前/最新版本、更新说明（由 `renderer/markdown.js` + `markdown.css` 按 GitHub 风格 Markdown 渲染标题、嵌套列表、粗体/斜体/删除线、行内代码、代码块、引用、分隔线与安全 `https://` 外链，先转义原始 HTML 防止 XSS；内容再长也不会截断，固定 `max-height: min(48vh, 400px)` 搭配不透明滚动区与 `contain: content` 在弹窗内高刷平滑滚动）、夸克网盘与百度网盘按钮；下载在弹窗内显示进度条、百分比与实时速度（500ms 轮询 `operation.progress`，防重入、窗口隐藏暂停），取消按钮立即请求 `operation.cancel` 并关闭弹窗，下载器随即删除 `.part` 临时文件。安装版下载完成后启动安装包，便携版只提示手动替换。
- 自动检查结果在 `state/update-check.json` 缓存 24 小时；24 小时内启动不再联网，关于页手动检查始终强制刷新。缓存保存完整 manifest，下载时可直接复用，避免重复检查。缓存写入的 `current_version` 与当前运行版本不一致时直接失效：用户升级后不会继续复用旧版本留下的“有更新”结果。
- 卸载时 Inno `[UninstallDelete]` 清理 `%TEMP%\FrameGen-Manager-Next`；`%LOCALAPPDATA%\FrameGen-Manager-Next` 由卸载结束时的确认框决定是否删除（静默卸载保留）。
- 启动后延迟静默检查一次；结果按 24 小时缓存。`update.json` 由发布脚本生成。
- 测试：`rust/crates/fgm-infra/tests/updates.rs`（本地 HTTP 清单 + 安装包下载）、`downloader.rs`、`update_source.rs`。

## 检查

- 读取可镜像的 `update.json` 清单；不再依赖 GitHub API `releases/latest`。
- 清单源按顺序尝试：GitHub raw → `ghfast.top` → `gh-proxy.com` → `ghproxy.net`；Gitee/对象存储可作为清单里的显式镜像地址。
- 清单包含版本、更新日志、安装包文件名、大小、SHA-256 和多个下载 URL；只有版本大于当前版本才提示更新。
- 所有清单源都返回 404（`update.json` 还没发布）时返回 `UpdateNotFound`：界面按“已是最新”提示，不当作网络故障，也不弹居中模态。
- 手动检查入口在“关于”页面。
- 比较当前程序版本与清单版本；忽略版本前缀和构建元数据。
- 有更新时显示当前版本、最新版本、更新日志和下载入口。
- 所有清单源都失败时启动检查静默失败；手动检查会显示错误。

## 下载

- 安装包只能来自清单校验过的 URL；前端不传入下载地址。
- GitHub Release 链接自动展开代理线路，代理优先、官方直连兜底；每个线路都重新计算 SHA-256。
- 下载前并发探测各线路的前 2 MB，选择吞吐最高的一条；选定后不再因速度中途换线，只有下载失败或大小/哈希不匹配时才回退到剩余线路。
- 下载到 `%TEMP%\FrameGen-Manager-Next\updates\<version>\`。
- 只有大小等于清单 `size` 且 SHA-256 完全匹配，才把 `.part` 改名为最终文件；失败删除半成品并换下一个线路。
- 每 180 ms 向界面发送 `update.progress`：已下载字节、总字节、百分比、实时速度和当前线路。
- 取消更新会取消 HTTP 流并删除整个版本临时目录；失败同样清理。
- **安装版**下载完成后自动调用 `updates.install`：校验文件位于更新临时目录、扩展名为 `.exe` 且文件名包含 `Setup`，然后延迟启动安装包并退出当前进程。
- **便携版**不自动执行下载文件，只保留文件并在弹窗中显示下载完成，避免把便携目录替换成安装版目录。
- C# 2.x 便携构建同样不会自动运行下载的安装包；安装版会自动运行。2.3.3 用户若在 `%TEMP%\FrameGen-Manager-Next\updates\<version>\` 看到已下载的 Setup 但没有自动启动，先手动运行一次；装好 2.4.15 后由新更新器接管。
- “网盘下载”打开发布页/备用网盘；链接在 `ui-electron/renderer/update.js` 中维护。

## 安装版

- 安装包使用 Inno Setup 6，每用户安装；安装向导允许用户选择安装目录。
- 安装/卸载界面跟随 Windows 显示语言：中文系统显示简体中文，其他语言显示英文。
- 发布只产出安装包，不生成便携 zip；便携版仅用于本地测试。
- 标准卸载入口为 Windows“设置 > 应用”中的 `FrameGen Manager-Next`，由 Inno 卸载器删除安装目录、快捷方式和卸载注册项。
- 卸载结束时由 Inno `[Code]` 弹窗询问是否删除本地数据目录（默认保留备份）；更新临时目录始终清理。Electron 版没有 `--uninstall-cleanup` 参数。
- 2.0.1 的 Velopack 安装会在 2.0.2 安装时清理旧安装文件/快捷方式/卸载项，但保留本地游戏库、配置和备份。
- 2.0.2 升级时根据 `install-manifest.txt` 清空旧安装目录后再写入新版本，避免旧文件残留。

## 界面约束

- 更新弹窗只通过“稍后”或关闭按钮退出；下载中“取消更新”立即可用。
- 更新按钮为绿色；下载完成后按钮变为完成状态。
