# REFramework 行为规格

## 目标

只为 **RE Engine** 游戏提供可选的 REFramework 组件，避免《怪物猎人：世界》等 MT Framework 游戏被误装 `dinput8.dll`。REFramework 不是“所有卡普空游戏”的通用补丁。

## 引擎判断

`Infrastructure/Library/EngineDetector`：

1. 在安装根目录、部署目录及其最多 3 级父目录查找：
   - `re_chunk_000.pak`
   - `re_chunk_000.pak.patch_*.pak`
   - `re_dlc_000.pak`
2. 命中任一标记 → `GameEngine.ReEngine`。
3. 没有 RE Engine 标记、但 EXE 名属于 MT Framework 已知集合（`mhw`、`mhworld`、`re5`、`re6`、`dmc4`）→ `MtFramework`。
4. 否则 `Unknown`。
5. 不通过 Steam/Epic 的 publisher 字段判断，避免联网、限流和非 Steam 游戏失效。

## 安装

- 关于页“RE 引擎”卡片的“RE 引擎自动安装 REFramework”开关默认开启，保存在 `AppSettings.AutoInstallReframework`。
- 仅在 `game.engine == ReEngine` 且该开关开启时，部署**帧生成或 DLSS5**都会自动安装 REFramework，不在详情页额外询问；已经存在时跳过并弹窗说明。
- REFramework 使用独立 pack `reframework`，文件为 `dinput8.dll` + `reframework_revision.txt`，版本和 SHA-256 固定在 `pack.json`。
- 安装前由部署引擎备份同名 `dinput8.dll`；卸载时只有当哈希仍匹配部署值才恢复/删除，用户替换过的文件保留并报告冲突。
- 启动资产对账发现内置 pack 版本高于已部署版本时，自动原位升级：先移除旧版本部署的文件（含新 pack 不再包含的旧文件），再安装新版本；原始备份保留，并在弹窗中告知旧 → 新版本。升级前按游戏库中的渲染 EXE 检查进程，运行中直接失败；失败保留旧 manifest/版本，下次启动重试。
- REFramework 安装失败时中止本次 DLSS5 安装，避免出现“DLSS5 已装但依赖没装”的半成品状态。
- 卸载 DLSS5（用户主动卸载）时尝试卸载本工具安装的 REFramework；资产更新触发的 DLSS5 清除**不**卸载 REFramework，避免连锁删除。没有我们的 manifest 时不动其他工具安装的同名文件。
- REFramework 使用 `dinput8.dll`，帧生成的代理选择必须避开该入口。帧生成页面收到 `reframeworkProxy=dinput8.dll` 时禁用该选项并提示。


## Rust 迁移状态（Phase 4）

- `fgm-infra/src/library/engine_detector.rs`：从目标目录、游戏库安装目录和 EXE 父目录分别向上最多 4 级查找 `re_chunk_000.pak`、`re_chunk_000.pak.patch_*.pak`、`re_dlc_000.pak`；命中判为 RE Engine；否则按 EXE 名（`mhw`/`mhworld`/`re5`/`re6`/`dmc4`）判为 MT Framework，其余 Unknown。
- `fgm-infra/src/reframework.rs`：`install_before_deploy` 读取 `config/app.json` 的 `autoInstallReframework`，只在开关开启、引擎为 RE Engine、目标目录实际不存在 `dinput8.dll` 且本地存在 `reframework` pack 时部署；部署走统一引擎，备份/回滚与哈希校验一致。`uninstall` 只处理本工具自己的 manifest，绝不按文件名删除其他工具的 `dinput8.dll`。
- 接入点：帧生成部署（`fgm_deploy_json`）与 DLSS5 安装在写入前调用；DLSS5 卸载在还原后调用 REFramework 卸载。
- 帧生成部署前会读取 `gameModes.engine`；RE Engine 且自动安装开关开启时，代理选择禁用 `dinput8.dll`，后端也会在 REFramework 安装前返回 `Conflict`，避免先装 REFramework 再被帧生成覆盖。
- 跳过判定以磁盘上 `dinput8.dll` 是否实际存在为准：若用户已自行安装 `dinput8.dll`（或本工具安装的 `dinput8.dll` 仍在），直接跳过不覆盖；若用户手动删除了 `dinput8.dll` 或重下游戏（即使目录残留 `reframework_revision.txt` 或备份目录仍存在旧的 `reframework` manifest），下次部署时会自动重新安装 `dinput8.dll`。
- 已知差异：pack 缺失时静默跳过而不是报错，避免没有资产的构建阻塞主功能。
- 测试：`engine_detector.rs` 单测（chunk/patch/安装根目录/MT/未知）、`tests/reframework.rs`（非 RE Engine 跳过、已有 `dinput8.dll` 跳过、dinput8 代理冲突、无 manifest 卸载不动第三方文件）、`reframework.rs` 单测（原位升级保留原始备份、清理新 pack 不再包含的旧文件、手动删除 `dinput8.dll` 或重下游戏后自动重新安装）。完整 pack 需要约 22 MB 资产，未纳入 CI 集成测试。

## 资产来源与双通道（每夜版 / 正式版）

- 支持在「资产管理」页自由切换 REFramework 通道（持久化在 `AppSettings.reframeworkChannel`，老版本默认 `nightly`）：
  - **每夜版（`nightly`，默认·通用）**：直连官方 `praydog/REFramework-nightly` Releases（GitHub API + ETag 缓存 + 免限流 Atom feed 兜底），自动拉取通用 `REFramework.zip`，仅提取 `dinput8.dll`（严格校验 64 位 PE，绝不释放 VR 文件）与 `reframework_revision.txt`；本地内置基线为 `nightly-01481`（pack 版本 `1.4.1481`，`dinput8.dll` 大小 22,507,008 bytes），在线更新版本映射为 `1.4.<build>`（界面展示上游真实 `nightly-XXXXX` 标签）。
  - **正式版（`stable`，官方稳定版）**：直连官方 `praydog/REFramework` Releases（例如 `v1.5.9.1`），因上游正式版没有单文件通用包而是按 10 款游戏分别打包（`RE2` / `RE3` / `RE4` / `RE7` / `RE8` / `DMC5` / `MHRISE` / `MHWILDS` / `DD2` / `SF6`），软件在后台一键自动拉取全部支持游戏的 `dinput8.dll` 到 `data/packs/reframework-stable/<version>/<GAME>/`（已下载的同版本文件自动跳过复用），无需用户手动挑选；部署时自动匹配该游戏专属正式版，未收录的新作自动安全回退至每夜版，绝不跨游戏误装 DLL。
- 结构变更保护：下载与解压全程隔离在 `cache/pack-staging/`，若上游归档缺失 `dinput8.dll` 或提取文件未通过 64 位 Windows PE 校验，立即中止并清理暂存目录，原有本地可用资产包保持不动。
- 旧版本部署会在启动或在线更新后被资产对账自动原位升级：先移除旧版本文件再安装新版本，保留原始备份，并弹窗告知旧 → 新版本。若用户当前选择了正式版（`stable`）通道，启动资产对账不会用内置每夜版覆盖已部署的正式版文件。

## 测试

- `Infrastructure.Tests/EngineDetectorTests.cs`：RE Engine 标记、补丁 pak、嵌套目录、MT Framework、干净目录。
- `docs/behavior/dlss5.md` 记录 UI 与卸载联动。
