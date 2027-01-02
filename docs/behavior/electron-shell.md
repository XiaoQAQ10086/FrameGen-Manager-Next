# Electron 外壳

本规格描述 Rust 核心 + Electron 桌面外壳。Flutter 版已从仓库删除；架构决策见 `docs/decisions/ADR-0017-electron-ui.md`。

## 运行形态

- Electron 主进程持有唯一窗口；Rust 核心通过 `fgm-node`（napi-rs）以 `.node` 插件加载。
- 渲染进程是 `ui-electron/renderer/` 下的静态 HTML/CSS/JS；`contextIsolation=true`、`nodeIntegration=false`、`sandbox=true`。
- 默认保持 GPU 硬件加速开启，确保 120Hz/144Hz/180Hz/240Hz 等高刷显示器上的滚动与合成流畅；同时通过 `--ui-disable-partial-swap` 与 `--disable-direct-composition-video-overlays` 规避 NVIDIA 驱动全局锐化/FXAA 与 Windows MPO 局部重绘导致的渐进花屏。若个别驱动环境仍有画面异常，可在「关于 → 外观」中开启 `softwareRendering`（兼容渲染模式，或通过环境变量 `FGM_SW_RENDER=1`）回退至 `app.disableHardwareAcceleration()`（重启生效）。
- `preload.js` 只暴露 `window.fgm.call(name, payload)` 与 `openUrl(url)`；渲染进程不接触 Node、文件系统或原生模块。
- 不使用 sidecar、本地 HTTP、WebSocket 或 JSON 行协议。
- 数据目录：开发时 `ui-electron/data`（可用 `FGM_DATA_DIR` 覆盖）；打包后为 exe 同目录 `userdata`。资产包目录：开发时仓库 `packs/`，打包后 exe 同目录 `packs/`。

## 桥接命令

`fgm-node` 的 `invoke(name, payload)` 异步执行（libuv 线程池），返回 JSON 信封字符串；主进程解析后经 IPC 返回对象。未知命令抛错。

| 名称 | 说明 |
|---|---|
| `version` | 产品版本（同步） |
| `library.list` / `library.scan` / `library.removed` | 库缓存、扫描、已移除 |
| `library.addManual` / `library.remove` / `library.restoreRemoved` / `library.forget` | 手动添加、移除、恢复、忘记 |
| `pickExecutable` | 原生 EXE 选择器 |
| `cover` | 封面路径；主进程补充 `url`（`file://`） |
| `gameModes` | 每局部署状态（帧生成/SM/DLSS5/ANR） |
| `proxyStatus` | 目标目录代理归属 |
| `gpu` / `gpuSpoof.inspect` / `gpuSpoof.apply` / `gpuSpoof.restore` | 显卡与型号伪装 |
| `paths` | 数据/资产/许可证/日志目录与链接 |
| `settings.get` / `settings.set` | 设置 |
| `deploy` / `restore` / `inspect` | 帧生成部署、还原、检查 |
| `sm.inspect` / `sm.inspectMany` / `sm.enable` / `sm.disable` / `sm.restore` | Smooth Motion |
| `dlss5.*` | DLSS5 安装/检查/还原/卸载/热键/旧版清理 |
| `anr.*` | ANR 当前包/在线检查/导入/下载/部署/还原 |
| `assets.inventory` / `assets.revertPack` / `packs.check` / `packs.install` | 资产管理清单、在线增量检查与更新、回退至内置基线版 |
| `logs.tail` / `logs.clear` / `diagnostics.export` | 日志与诊断 |
| `openFolder` / `openPath` / `openHags` / `restartComputer` | 系统动作 |
| `update.*` | 更新检查/下载/安装/打开 |
| `operation.progress` / `operation.cancel` | 长操作进度与取消 |
| `window.restore` / `window.save` | 窗口尺寸持久化 |

所有返回值沿用 FFI JSON 信封：`{"ok":true,...}` 或 `{"ok":false,"code":"...","context":[...]}`。

## 界面

- 顶栏：品牌图标/名称/版本/标语、9 个导航项（`DLSS-G 帧生成`、`FXFG`、`Smooth Motion`、`DLSS5`、`ANR 帧生成`、`资产管理`、`日志与反馈`、`关于`、`打赏`）、语言标签 + 下拉（`32px`）、日/月主题钮（`32px`）、最小化/最大化/关闭（`32px`）；无系统标题栏（`frame:false`），顶栏空白处可拖动，双击空白处最大化/还原，按钮区 `no-drag`。窗口通过 DWM `DWMWA_WINDOW_CORNER_PREFERENCE` 在 Windows 11 上四角圆角；Win10 保持方角，不使用 `SetWindowRgn`，避免非矩形窗口拖动时产生残影；默认 1360×880、最小 1360×820，保证导航和工具区不被挤压；导航右侧对齐，滑动胶囊（`.nav-indicator`）由 `dom-utils.js` 的 `moveSpringIndicator` 双子步速度继承弹簧驱动，支持快速连点可打断转向。
- 下拉选择器（`select.js`）：隐藏原生 `<select>`，用精工按钮 + body 级浮层菜单；选项节点在用户点击展开时才按需懒渲染（避免含多个下拉框的弹窗在首帧批量建 DOM）；展开使用 `--motion-spring-snappy` 弹簧动画，关闭带 `140ms` 可打断对称退场；选中项用强调色浅底加粗；点击外部/Esc/滚动关闭。
- 帧生成页：列表头 + `332px` 轻质感参考侧栏（GPU/HAGS、显卡型号伪装、资产文件夹、来源）+ 右侧主游戏卡片。
- 游戏卡片：52×70 封面/首字母、名称、来源/API/状态徽章、盘符大写路径、部署/还原/配置 + 28×28 图标钮（打开目录/移除；已移除启动游戏功能）。
- 部署/更新/公告弹窗：所有弹窗统一经 `modal.js` 的 `openModal()` 挂载并维护 `body.modal-open` 类名（禁止 `body:has()` 全页选择器与非白名单 `backdrop-filter`），仅对独立兄弟层 `.app-shell` 施加一次静态轻模糊（`filter: blur(2px)`，软件渲染模式下自动跳过），弹窗表单统一走 `.options` 两列子网格脊线（右边界 `400px`），动效唯一收口在 `motion.css`（`--motion-spring-fluid` 入场 + `150ms` 强 `ease-out` 对称退场）。
- 视觉与动效规范：完整层级、对齐、即时按压反馈与弹簧令牌基线见 [ui-design.md](ui-design.md) 与 `AGENTS.md` 第 4 节；严格遵循 `prefers-reduced-motion`、`prefers-reduced-transparency` 与软件渲染降级。

## 打包与体积

- `npm run package`：裁剪 Electron locale（仅 en-US/zh-CN）、移除 `default_app.asar`、应用文件打进 `resources/app.asar`（原生插件 `native/*` unpack），复制 `packs/` 清单并把 `assets/packs/` 的载荷叠加进去（不覆盖清单），复制 `licenses/`，用 rcedit 写入品牌图标与版本。
- 当前基线（含全部资产载荷）：解压约 1081MB，zip（Deflate）约 489MB，Inno LZMA2 安装包约 376MB。Electron 运行时约 312MB，其余为帧生成/DLSS5/SM/REFramework 资产。
- 内存基线：主/渲染/GPU/utility 合计 WorkingSet 约 380MB、Private 约 300MB；后续通过禁用无用特性、减少 DOM/IPC、延迟加载页面继续压。

## 测试与门禁

- `cargo fmt --check`、`cargo clippy --workspace --all-targets --all-features -- -D warnings`、`cargo test --workspace`。
- `ui-electron`：`npm run check`、`npm test`（含 native addon 冒烟、`perf-contract.test.js` 静态性能契约与 `spring-motion.test.js` 弹簧动效契约）、`npm run package`。
- 门禁脚本：`build/verify-rust-electron.ps1`（加 `-PerfCheck` 或单独运行 `build/check-perf-budget.ps1` 可执行真机冷启动与切页耗时预算门禁）；CI 使用 Node 24 + npm ci + 该脚本，不再安装 Flutter。
- 构建前关闭运行中的 `FrameGen-Manager-Next.exe` / `electron.exe`，否则原生插件被占用、`build:native` 复制失败。

## 已实现页面

- 帧生成：列表、卡片、部署/还原、移除、已移除弹窗、扫描、手动添加、启动、打开目录、GPU 顶号、资产目录、来源。
- Smooth Motion：兼容性面板、来源、说明、每局开启/关闭、启动/目录/移除；状态在内存缓存，切回页面立即渲染，10 秒内不重复读取 NVAPI。
- DLSS5：封面墙、检查、详情弹窗、安装/还原、启动/移除；详情显示当前 ReShade 呼出快捷键（默认 Home），录制时按钮显示“录制中...”，保存后保持弹窗打开；未部署时修改会保存在 pending 存储、下次安装写入 `ReShade.ini`；还原按钮仅在已部署时可点。
- ANR：组件包在线下载/导入/网盘、当前 GPU、要求说明、每局部署/还原。
- 资产管理：秒开本地元数据清单（零冷启动/切页哈希阻塞），集中展示 4 个内置资产包（帧生成、Smooth Motion、REFramework、DLSS5）以及按需下载/导入资产（ANR 帧生成包、DLSS5 渲染模型）的版本号、来源标签、文件数与总大小；支持卡片内原地展开完整文件清单、打开目录、统一「检查全部更新」与「一键全部更新」（并行检测 `packs.json`、FluxMotion Releases 与 ANR 在线源）、单包在线增量更新、已下载更新包安全「回退内置版」以及 ANR 下载/导入与 DLSS5 模型导入/切换/删除，更新或回退后自动联动已部署游戏对账。
- 日志：读取、格式化、打开目录、清理、导出诊断包。
- 关于：版本、更新检查/下载/安装、GitHub、许可证、启动扫描、RE Engine 开关、反馈。
- 打赏：微信/支付宝二维码。
- 顶栏语言选择：中/英运行时切换并写入设置；导航、页面标题与按钮文案跟随。
- 窗口尺寸/位置持久化到数据目录 `config/window.json`，越界时回退居中。
- 部署/还原/SM/DLSS5/ANR 长操作显示底部进度卡并轮询 `operation.progress`，提供取消。扫描游戏库不可取消，进度卡显示当前来源（Steam/Epic/Xbox/磁盘）、已完成来源数、已发现游戏数和剩余来源数；扫描结束后保留 450ms 的完成摘要。

## 未完成 / 后续

- DLSS5 详情已支持 API/代理选择与快捷键录制（字母、数字、F1–F12、Esc、空格、Tab、Enter）。
- 帧生成部署支持 XeSS 光流分辨率/无 HUD 选项；切到 XeSS 时优化档位与预设禁用。
- ANR 下载进度依赖全局进度轮询，连接阶段可能长时间显示不确定态。
- 更新源 `update.json` 尚未发布，更新检查会显示“已是最新”或错误。
- 真实游戏回归已完成帧生成部署/还原一轮（Worst Class Ever，部署 8 个文件后还原，1424 个文件哈希快照前后完全一致，2026-11-20）；启动/画面回归以及 SM/DLSS5/ANR 的真机回归仍未进行。
- 删除冻结的 C# 遗留树、正式发布流程仍未进行。
