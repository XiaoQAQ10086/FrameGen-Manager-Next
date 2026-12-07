# 内置资产升级与迁移

目标：程序升级后，已经部署过旧版内置资产的游戏能够安全地过渡到新资产，同时保留原始文件备份和可还原能力。

## 术语

- **程序版本**：`FrameGenManagerNext` 的版本，来自 `AppInfo.Version`。
- **Pack ID**：资产族标识，例如 `framegen.sm86`。一个功能对应一个稳定 ID。
- **Pack 版本**：`pack.json` 里的 `version`，与程序版本独立。
- **Manifest**：某次部署写入的 `deployment.json`，记录 pack id/version、每个目标文件的 SHA-256 和原始备份位置。

## 当前实现（2.0.0）

### 1. Pack 定位

`PackRepository` 依次扫描：

1. `FGM_PACKS_DIR`
2. `<exe>/packs`
3. 数据目录 `packs`
4. 仓库开发目录 `packs` / `assets/packs`

每个根目录下同一个 pack id 只允许一个 `pack.json`。现在不再“先找到哪个用哪个”，而是选择**版本最高且通过 schema 校验、`minAppVersion <= 当前程序版本`** 的那一份。没有兼容版本时回退到第一个可读 pack，由业务层返回精确的 `PackInvalid` 错误。

这样后续把下载资产放进数据目录时，旧下载不会遮蔽程序自带的新版资产。

### 2. 升级检测

打开游戏列表时，`DeploymentEngine.InspectAsync` 用当前 pack 重新生成计划，并与 manifest 比较：

- manifest 的 `PackId` 或 `PackVersion` 不同；
- 同一个相对路径的期望哈希不同；
- 新 pack 增加了 manifest 中没有的文件。

任一成立 → `Outdated`。文件内容被用户或第三方修改 → `Conflict`；文件缺失 → `Partial`。检查只读，不写游戏目录。

检查使用 manifest 中记录的部署选项（代理槽、优化等级、帧数、Preset、引擎、超分、XeSS），而不是弹窗默认值。这样用户改过的选项不会被误判成资产过期，升级时也能沿用原选项。

### 3. 用户可见行为

- 游戏卡片显示“需更新”。
- 主按钮从“部署”变成“更新”。
- 列表上方出现提示：`有 N 个游戏的内置资产已更新。点击“更新”即可升级到当前版本，原有文件备份会保留。`
- 不会在启动时静默改游戏目录。必须由用户点击“更新”。

### 4. 原地升级

`DeployAsync` 对旧 manifest 执行事务式升级：

1. 获取目标锁，拒绝并发写。
2. 对每个新文件：
   - 旧 manifest 已有原始备份 → 复用该备份，**绝不覆盖成我们自己的文件**；
   - 文件不存在 → 记录 `ExistedBefore=false`；
   - 当前文件哈希等于新 pack 或旧 pack 记录 → 视为我们写入的文件，不做新备份；
   - 其他情况 → 备份为原始文件。
3. 写 `Installing` manifest，临时文件 + 原子替换 + 写入后哈希校验。
4. 清理旧 manifest 中已不在新 pack 的文件：
   - 内容仍是我们写入的 → 有原始备份则恢复原文件，否则删除；
   - 内容被改过 → 保留并给出警告。
5. 写 `Installed` manifest，pack id/version 和文件哈希全部更新。
6. 任一步失败 → 回滚已写文件，manifest 标记 `RolledBack`。

因为原始备份始终保留，升级后仍然可以“还原”到安装帧生成之前的原文件。还原只依赖最新 manifest，不需要旧 pack 本体。

### 5. 兼容性

- `minAppVersion` 高于当前程序版本的 pack 不会被选中。
- `schemaVersion` 只支持 1。未来若必须破坏兼容，提升 schemaVersion 并让新程序同时支持旧版读取；旧程序遇到新 schema 会明确报 `PACK-001`，不会误部署。
- 降级程序不做自动迁移保证；便携版可以换回旧目录，已部署文件按最新 manifest 还原或重新部署。

## 发布流程约束

1. **pack ID 稳定**。同一个功能只改 `version`，不改 ID；文件增删、改名、换目录都只发新 pack。
2. **版本只增不复用**。`version` 使用 `x.y.z`；已发布版本的内容不可原地修改，否则哈希和 manifest 的语义会被破坏。
3. **程序与 pack 分开发布**。上游资产更新不必发程序；只有出现新步骤类型、新部署语义时才提升 `minAppVersion` 并升级 schema。
4. **打包前跑 payload 校验**。`fgm-next pack validate` 必须检查存在性、大小、SHA-256、INI 模板和安装器哈希。
5. **同一版本内不改哈希**。修 bug 时递增 patch 版本，例如 `6.8.0` → `6.8.1`。当上游 tag 带 `-bugfix` / `-hotfix` / `-fix` 等修补后缀（如 `dlssg_for_sm86` `0.4.3-bugfix`、`0.4.3-bugfix2`）时，资产包 `version` 可直接使用该 tag；`AssetUpdateService::is_newer_pack` 将 `-bugfix[N]` / `-hotfix[N]` / `-fix[N]` 视为高于同核心版本的修补版本并按数字比较修订序号（`0.4.3-bugfix2 > 0.4.3-bugfix > 0.4.3`），而常规 prerelease（`-alpha` / `-beta` / `-rc`）仍低于正式版。同时 `framegen.sm86` 在升级/还原无冲突时清理 `dlssg_sm86` 下的运行时日志与 JIT 缓存目录（含缺少 `ownedDirectories` 的 C# 2.x 遗留 manifest）。

## 在线增量更新（`packs.json` 已实现）

1. 数据目录使用 `packs/<pack-id>/<version>/`，保留当前版本和上一版本，供安全回退。
2. 仓库根目录维护 `packs.json` 索引：含 `schemaVersion`、`id`、`version`、`minAppVersion`、`notes`、`manifestUrl`/`manifestSha256`、`files[]`（文件级增量）或 `archive`（整包兜底）。
3. **文件级增量复用**：下载到 `cache/pack-staging/` 时，凡本地激活资产包中已存在且 SHA-256 一致的文件（如 `framegen.sm86` 中 161 MB 未变动的 NVIDIA 运行库）直接本地复用，只从镜像竞速下载变更文件；全部通过 schema 与全量 SHA-256 校验后再原子移入版本目录，并失效 `assets-fingerprint.json`。
4. **跨版本大更新安全拦截**：当 `schemaVersion != 1`、`minAppVersion > 当前软件版本` 或声明 `requiresInstaller` / 包含 `runInstaller` 步骤时，`PackUpdateService` 在检查阶段归入 `requiresAppUpdate`，并在安装接口中硬性拒绝（返回 `Unsupported`/`PackInvalid`，绝不下载或覆盖）。
5. **`PackLocator` 最高兼容版本选取**：同时扫描 `<exe>/packs` 与 `<data>/packs/<id>/<version>/`，过滤掉不兼容或校验失败的目录，按 `is_newer_pack` 选取版本最高的一份；软件升级自带更新内置包时自然覆盖旧下载缓存。
6. **启动后弹窗 + 顶部横幅引导**：启动异步调用 `packs.check`（带 6 小时结果缓存），检出可增量更新或需升级软件的大更新时，顶部常驻提示横幅并弹出一次启动弹窗；用户确认增量更新后自动执行 `assets.reconcile` 清理旧部署并刷新界面；若为跨版本大更新则明确提示已拦截下载并引导点击「检查软件更新」。

## 为什么不在启动时清空全部部署

“检测到资产更新 → 启动时卸载所有旧部署 → 让用户重新部署”能保证从干净状态开始，但不等于保证升级顺利：

- “卸载”必须还原原始文件；用户改过的文件会冲突，游戏在运行或文件被占用时无法还原。
- 启动时自动执行，用户没有选择余地；中途失败会留下半清理状态，比旧部署更难恢复。
- 一个 pack 更新不代表所有游戏都受影响；全量清理会让本来正常的游戏也要重新部署。
- 清空后到用户重新部署之间，游戏功能是缺失的；游戏数量多时成本很高。
- DLSS5 的卸载还涉及 ReShade 安装器/注册表等副作用，不适合静默执行。

推荐策略是：启动时只检测并提示，按 `familyId + packVersion` 找出真正受影响的游戏，提供“一键更新”或“稍后”；更新走现有的原地事务升级，保留原始备份和已选选项。只有遇到无法原地迁移的 schema 变化时，才在用户确认后做受影响 family 的清理，并把每局游戏的还原/冲突结果列出来。清理和更新都需要可中断、可恢复，不能依赖一次启动全部完成。当前首版的批量清除流程见 [asset-maintenance.md](asset-maintenance.md)。

## 测试

- `DeploymentEngineTests.UpgradingPackKeepsOriginalBackupsAndRemovesStaleFiles`：
  部署 v1 → 检查 v2 为 `Outdated` → 升级到 v2（替换文件、清理旧文件、新增文件）→ 还原后原始内容恢复、新增文件移除。
- pack schema / payload 测试见 `AssetPackValidatorTests`、`PackJsonSerializerTests`、`PackPayloadValidatorTests`。

## 已知限制

- 升级只覆盖同一 `familyId` 的部署；换功能目录需要用户先还原旧部署。
- 文件被占用时整次升级在写入前失败，不会留下半套新文件。
- 用户改过的旧文件不会被删除，会在升级警告中列出。
- 不做跨大版本 manifest 链式迁移；manifest 是自包含的，只需要 pack 哈希和备份路径。
