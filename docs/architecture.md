# 架构说明

## 1. 进程模型

Electron 主进程单进程嵌入 Rust 核心：

```
Electron 主进程 (main.js)
        ↓ napi-rs 原生插件
fgm-node → fgm-infra → fgm-core → fgm-domain
        ↑
preload.js（contextBridge 窄 API）
        ↑
renderer/（静态 HTML/CSS/JS，无 nodeIntegration）
```

没有本地 HTTP 服务、没有 sidecar、没有独立核心进程。长操作在 Rust 侧通过 `OperationRunner` 调度，渲染进程只接收结构化进度事件和错误码。

## 2. 工程结构

```
rust/crates/
  fgm-domain/   值对象、规则、ErrorCode、Pack schema；零平台依赖
  fgm-core/     用例服务 + 端口 trait；只依赖 domain
  fgm-infra/    Windows / 文件 / NVAPI / ReShade / Pack / 网络实现
  fgm-node/     napi-rs 插件；只做类型转换、句柄和异步调度
  fgm-ffi/      C ABI，供 CLI 与冻结的旧构建使用；无业务规则
  fgm-cli/      无 UI 验收入口

ui-electron/
  main.js       窗口、生命周期、原生调用
  preload.js    contextBridge 窄 API
  renderer/     页面模块、样式、l10n
  l10n/         ARB 文案源
```

依赖方向：

```
fgm-domain ← fgm-core ← fgm-infra
                  ↑          ↑
              fgm-ffi    fgm-node
                  ↑          ↑
                CLI      Electron 主进程 ← preload ← renderer
```

`fgm-domain` / `fgm-core` 顶部 `#![forbid(unsafe_code)]`；`unsafe`、FFI、Win32 只出现在 `fgm-infra` 的平台子模块、`fgm-ffi` 和 `fgm-node`。

## 3. 功能切片

```
fgm-core/src/features/<feature>/
  mod.rs
  service.rs
  ports.rs
  model.rs
```

功能包括游戏库、统一部署引擎、帧生成、Smooth Motion、DLSS5、ANR、REFramework、GPU 检测、资产包、诊断与设置。删除一个功能 = 删除对应目录 + 删一行注册。

## 4. Asset Pack

上游文件布局是数据，不是代码：

- `pack.json` 描述文件、目标路径、代理槽、INI 模板、安装步骤和哈希。
- 代码只实现通用步骤：`copyFiles`、`writeIni`、`runInstaller`、`removeStaleFiles`。
- Pack 独立版本、独立发布；加载和 CI 都校验路径穿越、哈希、大小、步骤类型、目标白名单、`minAppVersion`。
- 资产不进 git；发布为 Release 资产 + `packs.json` 索引 + 离线包。

## 5. 部署引擎

所有资产族共用一个 `BackupStore` 和状态机：

```
planned → backingUp → writing → verifying → installed
                                      ↘ rolledBack / partial
```

关键规则：

- 备份键为目标路径 SHA-256，manifest 记录每个文件的部署时哈希。
- 还原只删除“当前哈希 == 部署时哈希”的文件；用户改过的文件保留并报告冲突。
- 路径安全统一走 `SafePath`；写操作串行化并可通过 `OperationRunner` 取消。
- 失败只回滚本次实际写入的文件；完整回滚恢复旧 manifest。
- 不在启动时自动清理旧部署；每局游戏显式显示状态。

## 6. 错误与本地化

- Domain 定义 `ErrorCode` + 结构化字段，不返回用户文案。
- Core 返回 `Result<T>` / `AppError`。
- Electron 渲染层用 `ui-electron/l10n/*.arb` 生成 `renderer/l10n.js`，运行时切换中英文。
- 日志为英文结构化输出，带 operation id；进度事件只带稳定 key 和参数。
- 错误弹窗显示本地化文案、错误码和诊断复制按钮。

## 7. 数据与持久化

安装版：

```
%LOCALAPPDATA%\FrameGen-Manager-Next\
  config\app.json
  library\library.json
  packs\<pack-id>\
  backups\<family>\<sha256(target)>\
  logs\
  cache\covers\
  state\
```

便携版在 exe 同目录放 `portable.flag`，数据写到 `<app>\userdata`；不写注册表。`FGM_DATA_DIR` 可覆盖根目录用于测试。所有 JSON 带 `schemaVersion`，写入使用临时文件 + 原子替换，损坏文件隔离为 `.bad`。

## 8. UI

- `renderer/app.js`：应用壳、导航、页面调度与顶栏弹簧胶囊联动。
- `renderer/core.js` / `renderer/dom-utils.js`：公共状态、命令调用、可打断 Toast/浮动进度胶囊，以及双子步阻尼谐振子分段弹簧引擎（`moveSpringIndicator` / `syncSegmentedIndicator`）。
- `renderer/modal.js` / `renderer/select.js`：统一弹窗挂载（焦点捕获与 `body.modal-open`）及懒渲染可打断下拉菜单。
- `renderer/<page>.js`：帧生成、FXFG、Smooth Motion、DLSS5、ANR、资产管理、日志与反馈、关于、打赏页面模块。
- `styles.css` / `styles-modals.css` / `styles-views.css` / `theme.css` / `motion.css`：视觉层级、对齐网格、浅/暗主题与解析弹簧动效；`boot-theme.js` 在首屏前应用主题。
- 所有 UI 变更须遵守 `AGENTS.md` 第 4 节与 `docs/behavior/ui-design.md`，并受 `perf-contract.test.js`、`spring-motion.test.js` 与 `build/check-perf-budget.ps1` 约束。
- 渲染进程只依赖 `preload.js` 暴露的窄 API，不直接接触 Node、文件系统或平台实现。

## 9. 更新与分发

- 便携版优先；验收通过后生成 Inno Setup 安装包。安装包沿用 C# 2.x 的 AppId，支持原地升级。
- Electron 客户端读取 `main/update.json`；C# 2.x 旧客户端读取 `main/docs/update.json`，发布时两份同步。
- 安装包下载校验大小与 SHA-256，支持 GitHub 直连与镜像回退。
- 程序版本与资产包版本独立；发布前校验 SHA-256，代码签名暂缓。

## 10. 非目标

- 不做跨平台。
- 不做帧生成渲染。
- 不引入本地 HTTP / sidecar / 独立核心服务。
- 不做通用插件系统；Asset Pack 是唯一扩展点。
