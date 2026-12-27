# Smooth Motion 行为规格

来源：旧版 `sm.rs`、`scan.rs::classify_gpu` 与真机 NVAPI 验证。
新实现：`Core/Features/SmoothMotion`、`Infrastructure/NvApi`、`Infrastructure/SmoothMotion`、四套 SM pack。

## 前置条件

- 不设置任何显卡门槛：任何显卡（NVIDIA / AMD / Intel），甚至未检测到显卡时都允许尝试开启/部署。
- GPU 路由只决定部署哪个组件包；驱动版本只作界面参考信息。
- 能否真正生效取决于驱动与 NVAPI；写入失败会回滚组件并返回错误码。

## 组件包

| GPU 路由 | Pack | 文件 |
|---|---|---|
| `Sm86`、`NotNeeded`、`Unsupported`、未检测到 | `smooth-motion.rtx30` | `version.dll` |
| `Sm75`、`Gtx16`、`Pascal` | `smooth-motion.rtx20` | `version.dll`、`normal.asi`、`runtime-manifest.json` |

组件文件通过统一部署引擎写入游戏目标目录；同名原文件进入备份，记录在 `backups/smooth-motion/<targetHash>/`。

## 状态检查

`sm inspect`：

- 组件状态来自部署引擎（未部署/已部署/需更新/不完整/冲突）。
- 反作弊状态来自游戏目录（`BattlEye/`、`EasyAntiCheat/`、`EasyAntiCheat_EOS/`、`GameGuard/`、`XignCode/`、`BEClient*.dll`、`EasyAntiCheat*.dll/.sys` 等）；命中时 `antiCheat=true`，界面显示红色“反作弊”徽章和风险提示，但**不阻止开启**。是否继续由用户判断。
- 驱动状态来自 NVAPI：找到挂在该 EXE 上的 profile，读取设置 `0xB0D384C0`。
  - 值 1 → 开启；0 → 关闭；没有该设置 → 未知/跟随全局。
- 找不到 profile → `smEnabled=unknown`，profile 为空。

## 开启

1. 校验路由/驱动/目标目录。
1.1 检测游戏目录里的反作弊（`BattlEye/`、`EasyAntiCheat/`、`EasyAntiCheat_EOS/`、`GameGuard/`、`XignCode/`、`BEClient*.dll`、`EasyAntiCheat*.dll/.sys`、`BEDaisy.sys`、`vgk.sys` 等）只用于风险提示：命中时界面显示红色“反作弊”徽章和“可能被拦截/游戏可能崩溃”的提示，但部署照常执行。旧版工具同样只警告不拦截；部分单机游戏自带 EAC/BattlEye 目录但并不会加载。注意不要用宽泛的 `BE*.dll` 判断，否则会把 `BepInEx.dll` 误判成 BattlEye。
1.2 与帧生成互斥：若该目录存在我们的帧生成部署记录（状态不是 `Restored`/`RolledBack`），拒绝开启 SM，返回 `Conflict`；界面上该游戏显示红色徽章“冲突：已开启帧生成”，开启按钮锁定。关闭/还原 SM 仍可操作，用于解除冲突。
2. 部署对应组件包（备份同名原文件，哈希校验）。
3. 打开 NVAPI 会话，找出**所有**绑定该 EXE 的 profile：
   - 先用 `DRS_FindApplicationByName` 定位一个；
   - 再枚举 `DRS_EnumProfiles` + `DRS_EnumApplications`，把同样列出该 EXE（完整路径、相对路径或裸文件名）的 profile 全部收集起来。NVIDIA 的配置库可能同时存在多个绑定同一 EXE 的 profile（实测 PUBG 的 `PUBG` 与 `PLAYERUNKNOWN'S BATTLEGROUNDS` 都列了 `TslGame.exe`），`DRS_FindApplicationByName` 每次返回哪一个并不稳定；只写一个会出现“工具显示成功、驱动配置里却没开”。
   - 状态读取与开启/关闭使用同一套解析顺序：先 `DRS_FindApplicationByName`，失败后再枚举 application。只查直接接口会出现“设置已写入、卡片仍显示驱动未知”；实测 Banana Airways Demo 就是枚举能找到、直接接口找不到。
   - 找不到任何 profile 才创建/复用 `FrameGen Manager - <game>`，并把 EXE 挂上去；挂不上则失败，不写设置。
   - 创建/查找 application 时，`NVDRS_APPLICATION.appName` 只能放**裸文件名**，目录必须放在 `fileInFolder`（偏移 12296）。把完整路径塞进 `appName` 会让 profile 能保存、能按名字读回，但 `DRS_FindApplicationByName` 找不到它，界面就永远显示“驱动未知/未设置”、按钮也保持“开启”。
   - 拒绝写基础/全局 profile。
4. 第一次修改该游戏（或绑定 profile 集合变化）时，把每个 profile 的名、旧值是否存在、旧值内容写入 `backups/sm-profiles/<targetHash>.json` 的 `targets` 列表。
5. 对每个 profile 写入 1，统一保存，**换新会话逐个读回**；同时用 `FindProfileForExe` 验证该 EXE 确实能解析到 profile 且值为 1。任一项不满足都算失败，回滚组件文件，避免出现“组件已部署但驱动未设置”。
6. 如果 NVAPI 失败：回滚组件文件，返回 `NvApiCallFailed`。
7. 找不到 `nvapi64.dll` → `NvApiUnavailable`。
8. 任何一步失败都写 `sm enable failed` 日志，字段含 `game`、`code`、`reason`、`operation`、`status`；错误弹窗同时显示错误码与同一组上下文（`operation`/`status` 说明是哪一次 NVAPI 调用失败）。

## 关闭

- 写入 0 并读回。
- 同时通过部署引擎还原本工具写入的组件文件（版本 DLL 等），游戏目录里不留组件；有冲突的文件保留并报告。
- 没有我们的 manifest 时（旧版工具部署，或组件是另一个数据目录——例如便携版与安装版并存——部署的），按 30/20 系 pack 的文件哈希清理组件：只有哈希与 pack 完全一致的才删，用户替换过的文件不动。这种情况下关闭仍然成功，不会因为清单缺失而卡住开关。
- 不修改旧值记录（后续还原仍能恢复成最初的值）；再次开启会重新部署组件。

## 还原

1. 读取 `sm-profiles` 记录（`targets` 列表，旧记录只有单个 `profile`）；没有记录则尝试按 EXE 找 profile，找不到就视为无需还原。
2. 对每个记录的 profile：有旧值 → 写回旧值；没有旧值 → 删除该设置项（跟随全局）。
3. 换新会话逐个读回复核。
4. 全部匹配才删除记录。
5. 通过部署引擎还原本工具写入的组件文件；用户修改过的文件保留并报告冲突。
6. 本工具自建的 profile 可能保留为空壳，不删除 NVIDIA 预置 profile。

## NVAPI 关键点

- `nvapi64.dll` 通过 `nvapi_QueryInterface` 动态调用，不链接导入库。
- 每个 `NvApiSession` 必须成对调用 `NvAPI_Initialize` / `NvAPI_Unload`（`0xD22BDD7E`；NVAPI 没有 `NvAPI_Uninitialize`），并在 `Dispose` 时依次调用 `DRS_DestroySession`（`0xDAD9CFF8`）、递减初始化引用、释放库句柄。2026-10-31 发现旧实现的 `DRS_DestroySession` ID 写成 `0xDAEFF8B0`，该导出不存在；因为 destroy 是可选接口，会话从未释放，每次扫描约泄漏 20 MB 宿主内存。不能把 destroy 的缺失当作正常路径。
- 结构体版本字段：`size | (version << 16)`（低 16 位大小，高 16 位版本）；写反会得到 `-9`（结构体版本不兼容）。
- 设置结构体 12,320 字节；profile 4,116 字节；application V4 20,492 字节。
- 设置名必须填 `PLACEHOLDER`，否则驱动可能拒绝。
- `DRS_SetSetting` 的返回码不可信，必须读回复核。
- 基础 profile 句柄一律拒绝写入。

## Rust 迁移状态（Phase 2/4）

- `fgm-infra/src/nvapi/` 已实现：
  - `NvApiSession::open()`：加载 `nvapi64.dll`，`nvapi_QueryInterface` 解析导出，`NvAPI_Initialize` → `DRS_CreateSession` → `DRS_LoadSettings`
  - `base_profile` / `find_profile(name)` / `find_profile_for_exe` / `profile_name`
  - `find_profiles_for_exe`：直接接口 + `DRS_EnumProfiles` / `DRS_EnumApplications` 枚举，按完整路径、相对路径、裸文件名匹配
  - `create_profile` / `create_application` / `delete_setting`
  - `read_setting` / `read_smooth_motion` / `set_dword` / `save`
  - `Drop` 依次调用 `DRS_DestroySession`（`0xDAD9CFF8`，存在时）、`NvAPI_Unload`（`0xD22BDD7E`）、`FreeLibrary`；不调用不存在的 `NvAPI_Uninitialize`
- 结构体布局与 C# 版一致：设置 12,320 字节、profile 4,116 字节、application V4 20,492 字节、`appName` 只放裸文件名、目录放偏移 12,296。
- `fgm-infra/src/smooth_motion/`：
  - `SmProfileStore`：`backups/sm-profiles/<targetKey>.json`，记录每个 profile 的 `had/value` 和是否本工具创建；损坏隔离为 `.bad`。
  - `SmoothMotionService::inspect`：解析所有绑定 profile，读取 `0xB0D384C0`。
  - `SmoothMotionService::set`：无 profile 时创建 `FrameGen Manager - <exe>` 并挂 application；写入后保存、换新会话按 profile 名和 EXE 链接读回。
  - `SmoothMotionService::restore`：按记录写回旧值或删除设置，换会话复核后删除记录。
  - `SmoothMotionComponents`：按 GPU 路由选择 `smooth-motion.rtx30` / `rtx20`（未知路由回退到 `rtx30`，`Gtx16`/`Pascal` 回退到 `rtx20`），通过统一部署引擎写组件；目标已有帧生成 manifest 时返回 `Conflict`；还原走同一引擎。
  - `SmoothMotionFacade::enable`：不做显卡门槛；先部署组件，再写 NVAPI；NVAPI 失败时回滚组件文件。
  - `SmoothMotionFacade::disable`：先把设置写 0，再还原组件；`restore` 先恢复旧 profile 值，再还原组件。若游戏目标目录已不存在（如被移动、删除或卸载），`remove_components` 会跳过文件清理并移除残留的 `smooth-motion` 部署清单与空备份目录，不再报 `FileNotFound` 阻塞关闭或还原操作。
- `fgm-infra/src/gpu/gpu_detector.rs`：`nvidia-smi` 提供名称/驱动，`GpuDetector::classify` 提供路由和 `driver_supported`。
- FFI：`fgm_sm_inspect_many_json`、`fgm_sm_enable_json`、`fgm_sm_disable_json`、`fgm_sm_restore_json`。
- Electron：Smooth Motion 页批量读取状态，逐游戏开关和还原；失败显示 Toast。
- 尚未迁移：反作弊目录提示、BattlEye/EAC 误判规则、旧版无 manifest 的组件清理、真实游戏回归。
- 真机验证（RTX 3070）：会话可打开，基础 profile 的 Smooth Motion 设置为 `Some(0)`；对测试 EXE 的枚举查找返回 0 个 profile，无崩溃。
- 测试：`rust/crates/fgm-infra/tests/nvapi_session.rs`、`smooth_motion.rs`、`smooth_motion_components.rs`。

## 命令

```powershell
fgm-next sm inspect <target-dir> <game-exe>
fgm-next sm enable  <target-dir> <game-exe>
fgm-next sm disable <target-dir> <game-exe>
fgm-next sm restore <target-dir> <game-exe>
```

UI：Smooth Motion 页面，逐游戏右下角“打开文件夹 / 开启或关闭 / 垃圾桶移除”。未开启时只显示“开启”；开启成功后同一按钮变为“关闭”，关闭会写驱动开关为 0，并通过部署引擎移除组件文件；游戏模式读取部署清单时同时检查清单内文件是否存在，`version.dll`/`normal.asi` 被手动删除时卡片显示“组件不完整”，按钮变为【还原】并调用 `sm.restore`，不会继续显示“已开启/关闭”；再次开启重新部署。开启不再弹确认框。还原仍保留在 CLI，供需要彻底清理文件的场景使用。检出反作弊的游戏显示红色“反作弊”徽章和风险提示，但“开启”按钮保持可用；失败提示按错误码本地化，不再出现 `enable failed` 这类内部兜底文本。

跨模式与显卡门控：游戏卡片同时显示帧生成/ANR 部署徽章；已部署帧生成时显示“冲突：已开启帧生成”并锁定开启按钮。开启/关闭会广播库变更，其他模式页面与重新显示的页面都会刷新状态。桥接层不再按显卡型号/驱动版本拦截；未检测到 GPU 时按 `Unsupported` 路由选择组件包。Smooth Motion 兼容性与说明面板明确展示要求驱动为 `616.64 / 617.42`，当前驱动非这两个版本或未检测到显卡时以警示文案提醒用户“否则开启不会生效”。

## 真机验证（2026-10-29）

RTX 3070 / 621.01：

- `sm enable`：组件 `Installed`，NVAPI `smOk=True`，profile `Game.exe`，读回 1。
- `sm disable`：读回 0。
- `sm restore`：组件移除，设置回到 0，记录删除。

## 测试

- `Infrastructure.Tests/SmProfileStoreTests.cs`
- `Core.Tests/SmoothMotionGameRulesTests.cs`（BattlEye/EAC 目录、`BEClient*.dll`、`EasyAntiCheat*.sys`、`BepInEx.dll` 误判回归）
- `Core.Tests/SmoothMotionDeploymentServiceTests.cs`（反作弊存在时仍继续部署组件并写 NVAPI，防止再次误加硬拦截）
- NVAPI 读写为硬件依赖测试，未放入 CI；通过 CLI 在真机验证。

## 已知限制

- 首次为没有 NVIDIA profile 的 EXE 建 profile 后，还原只恢复设置，不主动删除空 profile。
- `nvapi64.dll` 不可用时功能整体不可用；不会回退到注册表。
- 不检查游戏是否正在运行；文件被占用时由部署引擎拒绝。

- 部署门槛：所有显卡都放行，不按型号或驱动版本阻断；左侧兼容性面板只展示检测到的型号与驱动版本。
- RTSS/Afterburner 冲突：RTSS 注入 `RTSSHooks64.dll` 后会调用 `version.dll` 的版本查询接口；Smooth Motion 的 `version.dll` 代理在部分游戏（如 WoW）会形成 VERSION.dll → RTSSHooks64 → VERSION.dll 递归并触发 `0xC00000FD` STACK_OVERFLOW。检测到 `RTSS.exe` / `RTSSHooksLoader*.exe` 时，只在 Smooth Motion 页显示红色警告（帧生成页不再显示），建议在 RTSS 中把该游戏的 Application detection level 设为 `None`，或退出 RTSS 后再启动游戏。管理器不自动修改 RTSS 配置。
- 与帧生成的互斥仍然生效（同一游戏不允许同时开启帧生成与 Smooth Motion）。

- **统一内置 SmoothMotion 3.0.0 Fix 40（2026-12-22 移除 FluxMotion）**：
  - 移除 `smooth-motion.fluxmotion` 资产包、FluxMotion 在线增量更新、`sm-config` 配置弹窗与双引擎切换入口，统一仅内置原版 **SmoothMotion 3.0.0 Fix 40**（`smooth-motion.rtx30` / `smooth-motion.rtx20`，原生统一支持 RTX 20 Turing SM 7.5 与 RTX 30+，零 NVAPI/零 DRS 写入、免重启，仅随安装包内置、不做在线增量更新）。
  - **旧版本升级无缝清理**：老版本（`2.6.8`–`2.6.14`）用户升级上来时，`app.json` 中的旧 `fluxmotionPrerelease` / `smoothMotionEngine` 字段会被安全忽略；启动对账 `assets.reconcile` 检测到已部署的 `smooth-motion.fluxmotion` 或旧版 `smooth-motion.rtx30@1.0.0` / `rtx20@2.8.5` 时，自动卸载旧文件、清理残留 `fluxmotion/` / `RTXMFG/` 目录与旧版 NVIDIA DRS 覆盖，并清理过期 `<data>/packs/smooth-motion.fluxmotion` 缓存目录，引导用户一键重新开启 Smooth Motion。
- **多代理入口与 `nvsmooth30.ini` 可视化配置（2026-12-24）**：
  - **5 代理入口与自动避让**：`smooth-motion.rtx30` / `smooth-motion.rtx20` 资产包同时包含统一核心 `version.dll` / `SmoothMotion30.asi` 与 MIT 许可的 **Ultimate ASI Loader v9.7.4 x64**（`ual/ual_x64.dll`，许可归档至 `licenses/smooth-motion/UAL_LICENSE.txt`）及 `nvsmooth30.ini` 模板。默认优先推荐单文件直放 `version.dll`；当 `version.dll` 被 DLSS5 / ReShade 或其他 MOD 占用时，`recommend_sm_proxy` 按 `version.dll → winmm.dll → dinput8.dll → d3d11.dll → dsound.dll`（RE Engine 自动跳过 `dinput8.dll`）自动推荐并生成 `<slot>.dll` + `<stem>.ini`（`LoadFromScriptsOnly=1`、`LoadExtraPlugins=SmoothMotion30.asi`）+ `SmoothMotion30.asi` + `nvsmooth30.ini`。
  - **免重装实时改配与旧版无缝兼容**：新增 `sm.updateConfig`（`smooth_motion_plan::update_sm_config`），支持在部署时及部署后免重装修改 `SourceFpsCap`（`auto` / `0` / `15..=1000`）与 `Logging`（`0` / `1`）；后端保留对 `ToggleKey`（默认 `F11`）的向后兼容，前端部署/配置弹窗与卡片精简移除游戏内开关快捷键设置项。对于此前仅部署单文件 `version.dll` 的旧版 Fix 40 用户，点击「配置」时自动补建 `nvsmooth30.ini` 并登记进清单，无冲突还原时同步清理 `nvsmooth30.ini`、`nvsmooth30.log` 与 UAL 配置文件；无清单孤儿清理仅在同目录存在匹配的 `SmoothMotion30.asi` 时才移除 UAL 壳，避免误删其他 MOD 的加载器。
  - **界面交互统一**：Smooth Motion 卡片统一为「部署（弹窗选代理与配置）→ 已部署后展示代理/FPS/快捷键徽章 + 配置 / 还原」，并在部署弹窗顶部展示醒目红字反作弊提示。
