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

- **双引擎并存与按需选择（2026-12-17 / 2026-12-21 更新至 3.0.0 Fix 40）**：
  - 同时内置**原版 Smooth Motion**（`smooth-motion.rtx30` / `smooth-motion.rtx20` 均升级至 `3.0.0-fix40` 统一 Driver Neural 组件，原生支持 RTX 20 Turing SM 7.5 与 RTX 30+，零 NVAPI/零 DRS 写入、免重启）与 **FluxMotion**（`smooth-motion.fluxmotion` `0.1.5-preview`），用户可在 Smooth Motion 页面左侧「Smooth Motion 引擎选择」面板一键切换（设置保存在 `app.json` 的 `smoothMotionEngine`，默认 `legacy` 原版 SM）。
  - **更新策略分离**：原版 Smooth Motion（`rtx30` / `rtx20`）**仅随安装包内置，不做在线增量更新**（资产管理页显示“仅随包内置”标签，不参与 `packs.check`）；FluxMotion 继续支持 GitHub Releases 在线增量更新与单游戏/全库增量同步。
  - **无缝升级与自由切换**：升级后启动对账 `assets.reconcile` 检测到旧版 `smooth-motion.rtx30@1.0.0` 或 `smooth-motion.rtx20@2.8.5` 部署时，自动清理旧组件并还原/清除旧版 NVIDIA DRS 驱动覆盖，引导重新部署 `3.0.0-fix40`；游戏卡片明确标出当前已部署的引擎徽章（`原版 SM` / `FluxMotion`），且当已部署引擎与左侧当前选中引擎不同时提供一键「切至原版 SM / 切至 FluxMotion」按钮。

## FluxMotion 引擎切换与文件级增量在线更新（2026-12-15）

- **底层引擎替换（界面保持名称 Smooth Motion）**：
  - 组件包统一为 `smooth-motion.fluxmotion`（预置 `0.1.5-preview` 基线），来源仓库切换为 `https://github.com/XiaoQAQ10086/FluxMotion`；保留对旧版 `smooth-motion.rtx30` / `smooth-motion.rtx20` 清单与遗留文件（`version.dll`、`normal.asi`、`runtime-manifest.json`、`RTXMFG/`）的启动对账清理与还原兼容。
  - **纯内存激活（不写入 NVIDIA DRS）**：FluxMotion 部署、关闭与还原不再写入 NVIDIA 驱动配置 `0xB0D384C0`（避免驱动在 `RDR2.exe` 等游戏中抢先预加载 `NvPresent64.dll` 导致 RTX 30 SM 8.6 补丁失效）；对旧版（`2.6.8`–`2.6.12`）或原版 SM 遗留的 `sm-profiles` 驱动开关记录，在部署 FluxMotion、增量同步或升级启动对账时自动还原清理。原版 Smooth Motion（`legacy`）继续保留 NVAPI DRS 开关联动。
- **GitHub Releases 单包校验 + 文件级增量在线更新**：
  - `fgm-infra/src/packs/fluxmotion_release.rs` + `fluxmotion_github.rs` + `fluxmotion_manifest.rs` 接入统一 `packs.check` / `packs.install` 管道。
  - **零文件下载轻量检查**：请求 `https://api.github.com/repos/XiaoQAQ10086/FluxMotion/releases`（带 `ETag` 条件请求缓存；API 限流时自动回退无配额 `releases.atom`），仅比对 `tag_name` 与资产 `updated_at`/`size`，版本一致时 0 字节文件下载直接跳过；页面与更新弹窗展示上游 Release 标题/版本号（`releaseTitle`）。
  - **拉取单包并校验内置 `manifest.json`**：发现新版本时拉取唯一精简包 `FluxMotion-<tag>-win64.zip`（多镜像 32 KB/s 熔断加速，若 API 提供 `digest` 则先校验 ZIP 哈希），解压后读取内置 `manifest.json` 逐一核验每个文件的 `size` + `sha256`（老版本无 `manifest.json` 时自动合成兜底），并在写入本地缓存时按 SHA-256 复用未变文件、仅更新变化文件。
  - **旧版 Smooth Motion 升级自动卸载与关闭驱动开关**（`asset_update_service/legacy_sm.rs`）：升级后启动 `assets.reconcile` 遇到旧版 `smooth-motion.rtx30` / `rtx20` 清单或游戏库内哈希匹配的孤立旧版文件 / 残留 `sm-profiles` 时，先检查游戏未运行，用真实游戏 EXE 恢复并确保关闭 NVIDIA 驱动 Smooth Motion 开关、卸载旧组件并清理 `RTXMFG/`（游戏运行中或外接盘离线时不持久化指纹，下次启动继续重试直到彻底清干净）。
  - **已部署 FluxMotion 游戏一键增量更新**：缓存升级后**不自动清空**已部署的 `smooth-motion.fluxmotion` 游戏，而是在 Smooth Motion 页面提供**一键增量更新已部署游戏**（`sm.syncGames`）：跳过运行中/不可达游戏，仅替换哈希变化的 `fluxmotion\fluxmotion_core.dll` 与当前选用的入口代理，**严禁覆盖已存在的用户 `fluxmotion.ini`**。
- **64 位检测、多代理槽位与链式加载**：
  - `pe_arch::ensure_x64_executable` 读取 PE COFF `Machine` 字段，阻止 32 位（x86）游戏部署。
  - 支持切换代理槽位：`version.dll`（默认）、`winmm.dll`、`dxgi.dll`、`dbghelp.dll`、`dinput8.dll`、`FluxMotion.asi`、`plugins/FluxMotion.asi`。
  - 当所选 `.dll` 槽位被其他第三方 Mod 占用时，返回 `Conflict`（含 `canChain=true`），用户可在游戏“配置”弹窗中改选空闲代理，或勾选链式加载把原 DLL 重命名为 `<name>-original.dll`（记录在 manifest 中，关闭/还原时自动改回原文件名）。
- **可视化 `fluxmotion.ini` 编辑与环境体检**：
  - 新增 `sm.configGet` / `sm.configSet` / `sm.packInfo` / `sm.syncGames`，支持在 `sm-config.js` 中无损注释编辑 `[General]`、`[Overlay]`、`[Logging]` 并一键打开 `<exe_dir>\fluxmotion\logs\`。
  - 页面左侧兼容性面板将建议驱动改为 `621.47`，检测 HAGS 与系统 `NvPresent64.dll`（`DriverAI` / `NVOF` 指示），明确注明实验性项目（仅在 RTX 30 系 + 621.47 验收、20 系未实测、不限驱动版本但需驱动支持 Smooth Motion、仅支持 RTX 20/30 系——软提示不硬锁按钮），并提供 GitHub Issues 与 QQ 群反馈入口。
