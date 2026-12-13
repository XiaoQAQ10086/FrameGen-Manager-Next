# GPU / 驱动行为规格

来源：真实机器对照与旧版 GPU 路由行为。
新实现：`rust/crates/fgm-infra/src/gpu/`、`rust/crates/fgm-node/src/`。

## 读取

- 名称与驱动：
  - 先通过 DXGI（`dxgi.dll` `CreateDXGIFactory1` → `EnumAdapters1` → `GetDesc1`，过滤 `SOFTWARE`/`REMOTE`/Microsoft Basic 及虚拟显示器）与 `Enum\PCI` + `cfgmgr32.dll`（`CM_Locate_DevNodeW(NORMAL)` 与 `CM_Get_DevNode_Status`，仅保留当前在位且已启动 `DN_STARTED` 的显示适配器）匹配出**真实在位的物理主显卡**（多显卡按 `DedicatedVideoMemory` 优先独显、再按 NVIDIA > AMD > Intel 排序；DXGI 与 PCI 均为空时回退读取内核易失键 `HKLM\HARDWARE\DEVICEMAP\VIDEO`）。不再盲目扫描 `Control\Class\{4d36e968-...}` 全表，彻底避免更换显卡未用 DDU 清理时把历史残余旧卡型号（如旧 N 卡）和旧驱动号当成当前显卡。
  - 若在位主卡为 NVIDIA（`0x10DE`）或未枚举到在位卡，则调用 `nvidia-smi.exe`（依次检查 `System32`、`Program Files\NVIDIA Corporation\NVSMI` 与 `PATH`）读取实卡名称与 NVIDIA 驱动号（例如 `621.47`）；当 `nvidia-smi.exe` 不存在或退出非零时，不再提前返回 `None`，而是回退到在位主卡的注册表记录（NVIDIA 归一化 `32.0.16.2124 → 621.24`，AMD `0x1002` / Intel `0x8086` 保留原始 Windows `DriverVersion`，如 `31.0.24033.1003`、`32.0.101.6647`）。
  - 全部来源均无法检测到有效显卡时返回 `None`，UI 在 `gpuLoaded` 完成后显示“未检测到显卡”，不再一直停留在“正在加载游戏库缓存...”。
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

- `fgm-infra/src/gpu/live_adapter.rs` & `gpu_detector.rs`：先以 `DXGI + cfgmgr32`（`CM_Locate_DevNodeW` / `CM_Get_DevNode_Status`）定位当前在位且已启动的主物理显卡及 `Driver` 类键（按独显显存与厂商排序）；主卡为 NVIDIA 时优先 `nvidia-smi` 以穿透伪装拿到真实硅片名与精确版本号，`nvidia-smi` 缺失或非 NVIDIA（AMD / Intel）时直接返回在位主卡（NVIDIA 归一化、AMD/Intel 保留原 Windows 驱动版本号）。
- 结果有 60 秒内存缓存和 24 小时磁盘缓存（`cache/gpu.json`），指纹包含 `vendorId:name|driverVersion`，换卡、更新驱动或伪装后自动失效；`gpu` IPC 同时返回 `rtss` 进程检测结果，供 UI 显示代理冲突警告。
- `GpuDetector::classify` / `classify_with_vendor` 按 `VendorId`（`0x1002` AMD / `0x8086` Intel）与名称映射 `GpuRoute`，覆盖 RTX 50/40、AMD/Intel/Arc、Quadro RTX、RTX A、RTX 30、GTX 16、RTX 2050、RTX 20、Titan RTX、Pascal 级别；NVIDIA 驱动 `major.minor >= 616.64`、AMD/Intel 默认 `driver_supported = true`。
- `fgm-infra/src/gpu/hags.rs`：`HagsProbe::read` 走 D3DKMT 实时 caps，失败时用 `HwSchMode` 注册表分类；`GpuDetector` 把结果并入 `GpuInfo.hags`。
- 伪装检查（`fgm_gpu_spoof_inspect_json`）额外返回 `liveName`；`GpuSpoofService::enumerate()` 同时通过 `CSConfigFlags=1` 与 `CM_Locate_DevNodeW` 过滤已拔除的幻影旧卡；AMD/Intel 机器无可用 `VEN_10DE` 适配器时面板禁用“应用伪装”并提示未检测到可修改的 NVIDIA 显示适配器。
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
