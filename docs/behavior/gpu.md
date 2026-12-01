# GPU / 驱动行为规格

来源：真实机器对照与旧版 GPU 路由行为。
新实现：`rust/crates/fgm-infra/src/gpu/`、`rust/crates/fgm-node/src/`。

## 读取

- 名称：`nvidia-smi --query-gpu=name --format=csv,noheader` 第一行；`nvidia-smi` 缺失时回退读取注册表 `HKLM\SYSTEM\CurrentControlSet\Control\Video` 的 `DriverDesc`，让 AMD/Intel 机器也能显示实际显卡名称（跳过 `Microsoft Basic` 适配器）；完全取不到时返回 `NVIDIA GPU not detected`。
- 驱动：`nvidia-smi --query-gpu=driver_version --format=csv,noheader` 第一行；回退路径读取同一注册表项的 `DriverVersion`（Windows 驱动版本号格式），仍取不到时为 `null`。
- HAGS：先枚举所有显示适配器（`D3DKMTEnumAdapters2`），对每个适配器调用 `D3DKMTQueryAdapterInfo(KMTQAITYPE_WDDM_2_7_CAPS = 70)` 读取 `HwSchSupported`（bit 0）和 `HwSchEnabled`（bit 1）；任一适配器报告已开启即视为开启。`D3DKMT_ADAPTERINFO` 的 LUID 是 `{u32 low, i32 high}`（对齐 4，整个结构 20 字节），不能用 Rust `i64`（会按 8 字节对齐，导致第二个适配器起句柄错位）。只查询主显示器 DC 会在核显/虚拟显示器上误判，因此枚举优先，枚举不可用时才回退到 `D3DKMTOpenAdapterFromHdc`。
- 注册表 `HKLM\SYSTEM\CurrentControlSet\Control\GraphicsDrivers\HwSchMode` 与实时状态合并：实时已开启 → `Enabled`；实时未开启但注册表为 `2` 时，只有 `HwSchMode` 所在键的最后写入时间晚于本次开机时间（5 秒容差）才判为 `PendingReboot`，否则认为设置已在重启后生效，按 `Enabled` 显示。这样不会再出现重启后永远“待重启生效”；实时未开启且注册表为 `1` → `Disabled`；实时未开启、注册表缺失时按适配器是否支持区分 `Disabled` / `Unsupported`。注册表缺失不当作关闭。
- 日志记录 `HAGS probe: state/live/supported/registry/detail`，其中 `detail` 是各适配器的 caps 原始值，用于诊断核显/虚拟显示器/驱动差异；不写注册表、不修改驱动配置。
- 不写注册表、不修改驱动配置。

## 检测时机

- 每个进程只执行一次 `nvidia-smi` 探测；结果由 `GpuService` 缓存，帧生成页、Smooth Motion 页和诊断包共享。
- Electron 主进程启动后开始预热探测，页面请求通常直接命中缓存。
- 调用方取消只取消自己的等待，不会取消共享探测；探测失败不缓存，下次请求会重试。
- GPU 卡片独立于游戏列表渲染，不再等待 `games.state` 完成。
- 检测结果在本次启动内视为稳定；HAGS 或驱动变更需要重启程序后刷新。

## GPU 路由

按顺序匹配（名称大写）：

| 顺序 | 条件 | 路由 |
|---:|---|---|
| 1 | 消费级 RTX 40/50（`RTX 40`/`RTX 50` 后两位为 50–90） | `NotNeeded` |
| 2 | 含 `AMD` / `RADEON` / `INTEL` / `ARC A` | `Unsupported` |
| 3 | 独立的 ` ADA` token（不是 `ADAPTER`） | `NotNeeded` |
| 4 | 含 `QUADRO RTX` | `Sm75` |
| 5 | 含 `RTX A` | `Sm86` |
| 6 | 含 `RTX 30` | `Sm86` |
| 7 | 含 `GTX 16` | `Gtx16` |
| 8 | 含 `RTX 2050` | `Sm86` |
| 9 | 含 `RTX 20` | `Sm75` |
| 10 | 含 `GTX 10/9/7`、`GT 10/9/7/6`、`MX1–MX5`、`QUADRO`、`TESLA` | `NoTensorCore` |
| 11 | 含 `TITAN RTX` | `Sm75`（新版改进） |
| 12 | 其他 | `Unknown` |

`Unknown` 是 fail-open：只提示，不阻断。

## 功能闸门

| 功能 | 部署条件 | 说明 |
|---|---|---|
| 帧生成 | 无显卡门槛 | 任何显卡、甚至未检测到显卡都允许部署；能否出帧由游戏与驱动决定 |
| Smooth Motion | 无显卡门槛 | 组件包按路由选择；NVAPI 写入失败会回滚 |
| DLSS5 | 无显卡门槛 | 图形 API 仍需可识别 |
| ANR | 无显卡门槛 | 只检查资产包与模式冲突 |

`GpuRoute` 与 `driver_supported` 只用于界面展示、日志和组件包选择，不再作为任何页面的部署闸门。GPU 名称/驱动版本仍会检测并显示，供用户判断。

表里的旧 C# 路由分类（`Supported` / `DriverTooOld` / `GpuNotSupported` / `GpuNotNeeded`）仅作为历史对照保留在旧版本；Rust 版不再据此拦截。

## 真实机器对照（2026-10-29）

```
GPU: NVIDIA GeForce RTX 3070
Driver: 621.01
Route: Sm86
FrameGeneration: Supported
SmoothMotion: Supported
HAGS: unknown
```

旧版对同一台机器的路由同样是 SM86；新版把 R580/616.64 闸门统一收敛到 Domain，后续部署引擎直接复用。

## Rust 迁移状态（Phase 4）

- `fgm-infra/src/gpu/gpu_detector.rs`：`GpuDetector::detect` 调用 `nvidia-smi --query-gpu=name,driver_version --format=csv,noheader`，5 秒超时；失败时回退读取 `HKLM\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-...}\<序号>` 的 `DriverDesc` / `DriverVersion`，把 `32.0.16.2124` 归一化为 `621.24` 后按同一路由规则分类。
- 结果有 60 秒内存缓存和 24 小时磁盘缓存（`cache/gpu.json`），磁盘缓存与注册表驱动版本绑定；GPU 伪装后会主动失效。`gpu` IPC 同时返回 `rtss` 进程检测结果，供 UI 显示代理冲突警告。
- `GpuDetector::classify` 纯函数按名称映射 `GpuRoute`，覆盖 RTX 50/40、AMD/Intel、Quadro RTX、RTX A、RTX 30、GTX 16、RTX 2050、RTX 20、Titan RTX、Pascal 级别；驱动 `major.minor >= 616.64` 才算支持。
- `fgm-infra/src/gpu/hags.rs`：`HagsProbe::read` 走 D3DKMT 实时 caps，失败时用 `HwSchMode` 注册表分类；`GpuDetector` 把结果并入 `GpuInfo.hags`。
- 伪装检查（`fgm_gpu_spoof_inspect_json`）额外返回 `liveName`（nvidia-smi 读到的运行时名称）；注册表枚举跳过 `CSConfigFlags=1` 的幻影适配器，避免旧驱动残留的显卡型号出现在“当前”一栏。应用伪装后 display-class `DriverDesc` 会被写成伪装名称，因此“驱动记录”优先使用 manifest 里保存的原始 `driverName`，没有伪装记录时才读当前 `DriverDesc`，避免把 50 系伪装名误显示成驱动记录。
- FFI：`fgm_gpu_json` 返回 `hags`（`enabled`/`disabled`/`pendingReboot`/`unknown`）、`hagsDetail`、`driverName`；`fgm_open_hags_json` 打开 `ms-settings:display-advancedgraphics`。
- Electron：帧生成页左侧显卡面板显示驱动、路由与 HAGS 状态，右侧提供“打开显卡设置”；状态为 `pendingReboot` 时提示重启。
- 该机器 2026-10-29 记录中的 `HAGS: unknown` 已由实时探针补齐（实测“已开启”）。
- Rust 测试：`gpu_detector.rs` 内单元测试覆盖路由和驱动阈值；`hags.rs` 覆盖 caps/注册表分类。

## 测试

- `Domain.Tests/GpuRouteClassifierTests.cs`
- `Domain.Tests/GpuCompatibilityTests.cs`

## 已知限制

- 注册表回退枚举显示适配器类键，跳过 `Microsoft Basic`、虚拟/远程/串流适配器；NVIDIA 优先，其次 AMD/Radeon，再次 Intel。NVIDIA 驱动号归一化，AMD/Intel 保留 Windows 驱动版本号；AMD/Intel 路由为 `Unsupported`，但 `driver_supported` 不按 NVIDIA 616.64 阈值判旧。ANR 允许 `Unsupported`（OptiScaler 支持 A/I），帧生成/SM/DLSS5 仍拒绝。
- 多显卡/虚拟显示器环境可能返回第一个非基本显示适配器，不保证与用户期望的主卡一致。
- 多 GPU 机器取第一行；如需选择器，后续在设置页增加。
- HAGS 缺失时显示未知，不当作关闭。注册表为 `2`、实时 caps 仍为关闭且设置是在本次开机后写入时才显示“待重启生效”；如果设置写入早于本次开机（已经重启过），显示“已开启”，避免驱动 caps 不刷新导致永久待重启。
- 多显卡机器会汇总所有适配器：任一适配器报告 HAGS 已开启即显示已开启，避免主显示器接在核显或虚拟显示器上时误报关闭。
