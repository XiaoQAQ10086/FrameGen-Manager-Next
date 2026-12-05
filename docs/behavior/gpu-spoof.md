# 显卡名称伪装行为规格

来源：旧版 `gpu.rs` 的 `enumerate` / `apply` / `restore` / `run_elevated`。
新实现：`Infrastructure/Gpu/GpuSpoofOperations.cs`、`GpuSpoofService.cs`、`FrameGenManagerNext.Elevated`。

## Rust 迁移状态（Phase 4）

- `fgm-infra/src/gpu_spoof/`：直接调用 Advapi32 读写注册表（`RegOpenKeyExW/RegQueryValueExW/RegSetValueExW`），不使用提权助手；`IsUserAnAdmin` 判断权限，非管理员返回 `AccessDenied`。
- 枚举：`Enum\PCI\VEN_10DE*` 实例，保留 `ClassGUID` 为显示适配器且 `Service=nvlddmkm` 的项；从 `Driver` 值取驱动记录名（如 `0002`），再读类键 `DriverDesc`；显示名取 `DriverDesc`，缺失时取 `DeviceDesc` 最后一个分号后的文本。
- 写入：白名单固定 2 个型号（5090/5060），按用户要求收敛可选列表。首次写入前把原始 `DeviceDesc`、驱动名、实例路径、目标名写入 `state/gpu-name/manifest.json` 并读回校验；写入后读回不一致会尝试写回原值并报错。重复应用保留最早的原始值，只更新 `applied`。
- 还原：`driver` 写回 `DriverDesc`（纯名称）；`backup` 使用 manifest 原始 `DeviceDesc` 并删除 manifest；没有备份返回 `ManifestMissing`。
- CLI：`fgm-next gpu spoof inspect|apply|restore`。FFI：`fgm_gpu_spoof_inspect_json` / `fgm_gpu_spoof_apply_json` / `fgm_gpu_spoof_restore_json`。
- Electron：帧生成页“显卡名称伪装”卡片显示适配器、白名单型号、当前伪装与还原按钮；非管理员时禁用并提示以管理员身份重启。
- 真机验证（2026-11-19，RTX 3070）：`inspect` 读取到实例/驱动名/DeviceDesc；应用 5070 Ti 后注册表读回一致；`restore backup` 恢复 `@oem49.inf,%nvidia_dev.2484%;NVIDIA GeForce RTX 3070`；再次应用后 `restore driver` 写入纯名称，随后 `restore backup` 恢复原始值并删除 manifest。

## 目标

少数游戏只按显卡型号决定是否开放帧生成设置。该功能把 NVIDIA 显示适配器的
`HKLM\SYSTEM\CurrentControlSet\Enum\PCI\<VEN_10DE...>\<实例>\DeviceDesc`
改成固定白名单中的 50 系型号。

## 枚举规则

| 编号 | 条件 | 行为 |
|---|---|---|
| SPOOF-001 | 类键 `...\Control\Class\{4d36e968-...}` 下四位数字子键 | 读取 `DriverDesc`，仅保留含 `NVIDIA` 且 `MatchingDeviceId` 以 `PCI\` 开头的项 |
| SPOOF-002 | `Enum\PCI\VEN_10DE*` 实例 | 仅保留 `ClassGUID` 为显示适配器、`Service` 为 `nvlddmkm` 的实例 |
| SPOOF-003 | 实例 `Driver` 值形如 `{...}\0000` | 用最后一段匹配类键子键，得到驱动记录名称 |
| SPOOF-004 | `DeviceDesc` 为 `@oem.inf,%...%;显示名` | 显示名取最后一个分号后的文本 |

## 写入规则

| 编号 | 条件 | 行为 |
|---|---|---|
| SPOOF-010 | 目标名称不在白名单 | 返回 `InvalidArgument`，不写注册表 |
| SPOOF-011 | 首次修改 | 把 `DeviceDesc` 原始值、驱动名、时间写入 `state/gpu-name/manifest.json` |
| SPOOF-012 | 已存在备份 | 保留最早的原始值，只更新 `applied` |
| SPOOF-013 | 备份写入后读回失败 | 返回 `BackupCorrupt`，不写注册表 |
| SPOOF-014 | 写 `DeviceDesc` 后读回不一致 | 尝试写回旧值，返回 `GpuSpoofFailed` |
| SPOOF-015 | 只修改 `DeviceDesc` | 不修改 `HardwareID`、`CompatibleIDs`、`Driver`、`Service`、`Mfg` 或类键 `DriverDesc` |
| SPOOF-016 | 还原为驱动名称 | 写回 `DriverDesc`，彻底去掉伪装 |
| SPOOF-017 | 还原为原始值 | 使用备份中 `ExistedBefore && Original`；缺失时返回 `BackupCorrupt` |

## 提权

- 主程序不是管理员时，启动同目录 `fgm-next-elevated.exe`，`Verb=runas`，只传：
  - `--gpu-apply <preset> <result.json>`
  - `--gpu-restore driver|backup <result.json>`
- 助手不接受其他命令；结果写临时 JSON（`ok`、`code`、`message`），父进程读取后删除。
- 用户取消 UAC（Win32 1223）→ `ElevationCancelled`；助手缺失 → `ElevationRequired`。
- 主程序已经是管理员时直接写入，不再启动助手。

## 已知副作用

- 显卡名与硬件 ID 不一致，内核级反作弊可能判定异常。
- NVIDIA App / 驱动安装程序可能识别错误型号。
- 重装驱动后可能被重置。
- 需要重启才在系统界面生效。
- 只在用户明确确认后执行；原始值在写入前已备份。
- 应用/恢复确认使用应用内模态框，不使用浏览器原生 `confirm()`；应用确认中目标型号以徽章展示，关键警告使用红色，按钮跟随当前界面语言。

## 测试

- `GpuSpoofTests.DisplayNameUsesTextAfterLastSemicolon`
- `GpuSpoofTests.PresetsExposeTwoUiChoicesButKeepFullWhitelist`
- CLI `gpu spoof inspect` 在 RTX 3070 上读取到驱动名、硬件 ID、Enum 键。

## Electron/Rust 实现状态（2026-11-22）

- 备份文件 `state/gpu-name/manifest.json` 先按 Rust 格式解析；失败时尝试 C# 2.x 的 `{schemaVersion, savedAt, entries:[{enumKey, existedBefore, original, applied, driverName}]}` 格式，取一个条目迁移成单适配器 manifest 并原子写回，`original` 为空时用 `driverName` 兜底。
- 两种格式都无法解析时，把文件重命名为 `manifest.json.bad` 并按“没有备份”处理，不再返回 `Internal`。这样显卡伪装面板和帧生成页的 `refresh()` 不会因为一个可选备份文件损坏而整体失败（2.3.6 之前升级用户会遇到“扫描失败：Internal”、左侧面板一直显示“正在加载游戏库缓存…”）。
- 迁移逻辑有单测：`migrates_the_csharp_backup_format`、`quarantines_an_unreadable_manifest_without_failing_the_page`。
- 应用/还原需要写 HKLM；普通权限启动时由 Electron 主进程自动用 `Start-Process -Verb RunAs` 启动一个无窗口的自身进程完成操作（一次 UAC），结果通过临时 JSON 回传，取消 UAC 会返回 `ElevationCancelled`，不修改任何名称。
- 应用伪装时写三处：Enum 的 `DeviceDesc`、显示类键 `Control\Class\{GUID}\<index>\DriverDesc`（通过实例键 `Driver` 值定位）、以及 `Control\Video\{GUID}\0000` 的 `DriverDesc`/`HardwareInformation.AdapterString`/`HardwareInformation.ChipType`（用 Enum 的 `HardwareID` 前缀匹配 `MatchingDeviceId`）。任务管理器、DXDIAG、WMI 都会读取这些名称，**需要重启**才刷新；只改 `DeviceDesc` 时软件内立即显示新名称，但任务管理器可能仍是驱动原名。附加写入失败不阻断操作，还原时全部写回 `manifest.driverName`。
- 2.5.2 后补强：若标准 Windows 10/11 上 `Enum\PCI` 实例键仍由 `NT AUTHORITY\SYSTEM` 持有而阻止已提权的 `KEY_WRITE`（返回 Win32 5），`gpu_registry` 通过 `registry_acl::grant_admin_write`（开启 `SeTakeOwnershipPrivilege` 并为 `BUILTIN\Administrators` 追加写 ACL）后重试打开；写入 `DeviceDesc` 失败时会回滚/清理尚未生效的 `manifest.json` 避免状态残留；提权子进程等待 `app.whenReady()` 且禁用 GPU 加速，主进程/提权进程未捕获异常与失败原因均写入 `fgm.log`。
