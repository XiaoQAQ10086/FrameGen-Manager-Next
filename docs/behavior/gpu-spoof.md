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
- 2.5.2 后补强：若标准 Windows 10/11 上 `Enum\PCI` 实例键仍由 `NT AUTHORITY\SYSTEM` 持有而阻止已提权的 `KEY_WRITE`（返回 Win32 5），`gpu_registry` 通过 `registry_acl::grant_admin_write_in`（开启 `SeTakeOwnershipPrivilege` 与 `SeRestorePrivilege`，临时为 `BUILTIN\Administrators` 追加写 ACL）后重试打开；写入 `DeviceDesc` 失败时会回滚/清理尚未生效的 `manifest.json` 避免状态残留；提权子进程等待 `app.whenReady()` 且禁用 GPU 加速，主进程/提权进程未捕获异常与失败原因均写入 `fgm.log`。
- 2026-12-08 注册表写入安全加固：
  - **临时权限与 RAII 自动还原**：`registry_acl::AclGuard` 在修改权限前通过 `READ_CONTROL` 快照键的原始 Owner、DACL 与 `SE_DACL_PROTECTED` 保护位；`WritableKey` 在 `Drop` 时先关闭写入句柄再释放 `AclGuard`，自动按原保护位恢复原始 DACL 并通过 `SeRestorePrivilege` 将所有者还回 `NT AUTHORITY\SYSTEM`，不在系统硬件注册表键上遗留长期权限改动。
  - **保留原值类型且仅改已存在辅助项**：`Control\Class\{GUID}\<index>` 与 `Control\Video\{GUID}\0000` 统一经 `write_existing_values` 批量写入——仅修改已存在且类型为 `REG_SZ`、`REG_EXPAND_SZ` 或 `REG_BINARY` 的键值，并严格按原类型写回（如部分 WDDM 驱动的 `REG_BINARY` UTF-16LE 不被强改 `REG_SZ`）；不存在或非字符串类型（如 `REG_DWORD`）的键值一律跳过，且若该键无待改项则不打开写句柄也不触碰 ACL。
  - **回归测试**：`gpu_spoof_tests` 在隔离的 `HKCU` 临时键上验证了原值类型保留/跳过缺失与 `REG_DWORD`、非受保护与受保护只读 DACL 还原，以及 `NT AUTHORITY\SYSTEM` 所有者 + 受保护只读 DACL 写入后完整还原（SDDL 一致且重新拒绝直写）。
- 2026-12-15 安全回退（严格恢复 SPOOF-015）与全链路审计日志：
  - **应用阶段严格收敛为单键（SPOOF-015）**：`GpuSpoofService::apply_audited` 仅写入 `HKLM\SYSTEM\CurrentControlSet\Enum\PCI\<VEN_10DE...>\<instance>\DeviceDesc`，不再修改 `Control\Class\{4d36e968-...}\<index>\DriverDesc` 或 `Control\Video\{GUID}\0000\*`，避免干扰 WDDM / Optimus / MUX / 内核显示子系统及 `TrustedInstaller` 受保护视频键。
  - **历史版本无损还原兼容（v2.5.3–v2.6.7）**：`GpuSpoofService::restore_audited` 恢复 `DeviceDesc` 后，通过 `gpu_spoof_legacy::restore_legacy_auxiliary_keys` 与 `gpu_registry::restore_matching_values` 对旧版可能写过的 `Control\Class` 与 `MatchingDeviceId` 非空的 `Control\Video` 键执行“按值匹配还原”——仅当键值当前内容仍等于 `manifest.applied_name` 时才按原注册表类型写回 `manifest.driver_name`，不匹配或缺失的值一律不触碰。
  - **ACL 与特权加固**：`registry_acl::grant_admin_write_in` 在获取所有权前显式拒绝所有者为 `NT SERVICE\TrustedInstaller`（`S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464`）的键；启用 `SeTakeOwnershipPrivilege` 与 `SeRestorePrivilege` 时严格校验 `AdjustTokenPrivileges != 0 && GetLastError() == 0`，未同时获得两项特权前绝不夺取所有权（防止改坏所有权后无法归还）；新增 `AclGuard::restore_now() -> Result<(), i32>` 显式上报 DACL/Owner 还原错误而非在 `Drop` 中静默吞掉。
  - **结构化审计日志**：`fgm-ffi/src/commands_gpu_spoof.rs` 在 `gpuSpoof.apply` 与 `gpuSpoof.restore` 的执行前、成功与失败路径统一通过 `log_event` 写入 `logs/fgm.log`（含 `op`、`adapterIndex`、`instance`、`from`、`to`、`aclUsed`、`aclRestoreError`、`legacyRestored`、`legacyWarnings`、`code`、`reason`）；一键还原的 `restore_gpu_spoof` 同样记录 ACL/旧键清理警告。
  - **UI 风险与黑屏恢复提示**：同步更新 `app_zh.arb` / `app_en.arb` 警示文案，明确仅改设备名称、提醒双显卡笔记本与反作弊用户谨慎操作，并写明黑屏时进入安全模式用 DDU 或官方驱动覆盖重装的恢复步骤。
- 2026-12-23 失效设备实例路径自愈（修复 GitHub Issue #15）：
  - **死锁根因**：当用户应用过显卡名称伪装后，因驱动更新或 PCI 重新枚举导致显卡注册表实例路径变更（旧 `Enum\PCI\...\<instance>` 不再存在或变为幽灵设备），旧的 `state/gpu-name/manifest.json` 仍指向失效实例，使应用伪装报 `Conflict`、恢复显卡名报 `InvalidArgument`。
  - **自动对账与归档自愈**：`gpu_spoof_manifest::reconcile_manifest` 在 `inspect`、`apply_audited` 与 `restore_audited` 入口统一校对活跃 NVIDIA 适配器（路径大小写不敏感匹配）。若记录实例既不在活跃适配器中，且（注册表键已不存在 **或** 当前已枚举到其他活跃 NVIDIA 适配器），则将旧备份原子归档为 `state/gpu-name/manifest.stale.json`、移除 `manifest.json`、刷新 GPU 缓存并写入英文结构化日志 `gpu spoof stale manifest cleared`；多卡同时活跃时仍严格保留跨卡冲突保护，无活跃适配器且注册表键仍在时（如安全模式/临时禁用）亦保留备份不误删。
  - **回归测试**：`gpu_spoof_manifest::tests` 覆盖实例路径变更自愈、C# 2.x 旧备份升级后失效实例自愈、大小写不敏感匹配、多卡冲突保护、以及安全模式无活跃适配器但键仍存在时的备份保留。
- 2026-12-27 多显卡（双 N 卡）主卡优先排序、选卡界面与 `instancePath` 精准定位：
  - **问题根因**：旧版 `enumerate()` 仅按 `Enum\PCI` 实例路径字母序排序，且前端硬编码 `adapterIndex: 0`，双 N 卡系统中副卡（如较小设备 ID 或靠前槽位）可能排在下标 `0` 导致误伪装副卡。
  - **后端排序与精确寻址**：`gpu_spoof_service::sort_adapters_by_dxgi` 结合 `dxgi_probe::enumerate_dxgi_adapters()` 按 `dedicated_vram` 降序、DXGI 输出顺位升序、`instance_path` 字典序排序，确保高性能游戏主卡默认位于下标 `0`；`apply_audited_for` / `restore_audited_for` 与 `gpuSpoof.apply` / `gpuSpoof.restore` 支持可选 `instancePath` 大小写不敏感精确匹配（向下兼容仅传 `adapterIndex` 的旧调用）；`gpuSpoof.inspect` 透出每张卡的 `driverIndex` / `dedicatedVramMb` 以及 `applied.instancePath` / `applied.adapterIndex`。
  - **前端多卡选择器与升级兼容**：单卡用户界面不变；检测到 ≥ 2 张 NVIDIA 适配器时在「显卡型号伪装」卡片展示「目标显卡」下拉框（附带显存大小，同名双卡附 `#driverIndex` 区分），应用前确认弹窗明确写出目标显卡名称。若旧版本升级前已误伪装副卡，打开面板时自动聚焦该已伪装适配器，切到另一张卡时禁用应用并提示先还原，还原按钮始终按 `applied.instancePath` 精准还原对应显卡。
  - **回归测试**：Rust `gpu_spoof_tests` 覆盖异构双 N 卡主卡优先排序、同型号双卡无重复认领排序与 `instancePath` 解析；Electron `framegen-spoof-state.test.js` 覆盖多卡默认选主卡、同名卡区分、旧版已伪装副卡自动聚焦与精准还原、跨卡切换冲突提示。
