# 资产更新与旧部署清除

目标：软件升级后，如果内置资产 pack 版本发生变化，启动时自动检测受影响的游戏。REFramework 是自包含小资产，直接自动原位升级（移除旧版本部署文件后安装新版本，保留原始备份）并在弹窗中告知；帧生成、Smooth Motion、DLSS5 则清除旧部署，在弹窗中列出资产、版本变化和受影响的游戏，引导用户重新手动部署。不会自动重新部署其他资产。

## 触发条件

- 只比较部署 manifest 中记录的 `PackId` / `PackVersion` 与当前可解析 pack 的版本。
- 两者相同 → 不处理。
- manifest 不存在、已 `Restored` 或 `RolledBack` → 不处理。
- pack 缺失、版本不同 → 该游戏进入对应功能分组。
- 用户修改文件导致的 `Conflict` 但不涉及 pack 版本变化 → 不触发批量清除，仍按单游戏冲突处理。

检测本身只读；REFramework 自动升级会在检测阶段写入游戏目录并立即告知，其他资产只负责清除。

## 功能分组

| 功能 | 部署目录 | 处理方式 |
|---|---|---|
| 帧生成 | 游戏目标目录 | 部署引擎还原原文件 |
| Smooth Motion | 游戏目标目录 | 还原文件并关闭驱动级 SM 设置 |
| DLSS5 | 游戏目标目录 | Rust 部署：校验并清除旧版受管 ReShade 代理（若部署前存在用户原 ReShade 则从备份恢复，若被修改则报冲突保留）、GITC 文件和 `GITC-Uplift` 目录，同时保留 `ReShade.ini`；C# 2.x 部署：pack 文件清除后，额外按内置/历史 6.8.0 ReShade 哈希校验删除旧代理，并备份清理旧 `ReShade.ini`、日志、Preset。两种情况都不卸载 REFramework |
| REFramework | 游戏目标目录 | 自动原位升级：移除旧版本部署文件后用新 pack 重新部署，复用原有备份，并弹窗告知 |

只有某个功能确实存在版本变化的部署时，才显示该功能；例如只有 SM 更新，弹窗只显示 SM。

## 用户流程

1. 启动时自动检测（`assets.reconcile`），不需要用户确认。
2. REFramework 有更新：
   - 直接原位升级：移除旧版本部署的文件（旧版本遗留、且新 pack 不再包含的文件一并清理），安装新版本，复用原始备份，manifest 的 `PackVersion` 更新为新版本。
   - 弹窗告知“内置 REFramework 资产已更新”，按游戏列出旧版本 → 新版本。
   - 升级失败（例如游戏正在运行、文件被占用）进入失败列表；保留旧部署和指纹，下次启动自动重试。
3. 帧生成、Smooth Motion、DLSS5 有更新：
   - 自动清除旧部署（还原/卸载规则见上表），不自动重新部署。
   - 弹窗按游戏显示**游戏名和封面**，并标明受影响的资产（帧生成 / SM / DLSS5 / REFramework）；不再显示 pack 版本号。
4. 弹窗只展示结果，点击“知道了”关闭；没有“稍后”/“一键清除”的二次确认。

## 成功与失败判定

- 帧生成 / SM：还原报告必须 `Conflicts=0`；SM 的驱动设置写回是尽力而为，失败只记录日志，不阻塞文件清除。
- REFramework 自动升级：新 pack 写入并校验通过，manifest 的 `PackVersion` 更新为新版本；旧版本不在新 pack 里的文件必须被移除；原始备份记录保留，卸载时仍能恢复用户最初的文件。
- DLSS5：Rust 部署清除报告 `Conflicts=0`，移除受管旧代理（或恢复用户原代理备份）并保留 `ReShade.ini`；C# 2.x 部署额外用内置及历史 6.8.0 ReShade 模块哈希校验并删除旧代理，旧 `ReShade.ini` 先备份到 `state/legacy-dlss5/` 再清理，日志和 Preset 一并删除。无法校验的 ReShade 代理保留并写入 warning。
- 成功清除：丢弃该部署的 pack 记录；Rust DLSS5 保留 `ReShade.ini` 的 `Restored` manifest；C# DLSS5 清理后不保留代理/INI。REFramework 升级成功则保留 manifest 和原始备份。
- 失败：保留 manifest 和备份，列出错误码和原因；用户关闭游戏/杀毒软件后，REFramework 下次启动自动重试，其他资产按清除流程重试。
- 用户修改过的文件不会被强删；会作为失败/冲突列出。
- 目标目录不存在且已不在游戏库中的记录视为失效残留：对账时删除对应 manifest、备份目录、锁文件和 SM profile，不再弹“未能清除”。目录暂时不可用但游戏仍在库中（如外接盘离线）时保留记录并跳过，不误删备份。
- DLSS5 清除不再调用 REFramework 卸载，避免同一次对账里“先升级 REFramework、又被 DLSS5 清除删掉”的连锁删除。

## C# 2.x（FrameGen-Manager-Next）部署

- C# 2.x 的 manifest 位于同一 `backups/<family>/<key>/manifest.json`，camelCase 字段和字符串枚举与 Rust 兼容；family `framegen` 自动映射到 `framegen.sm86`。
- `files[].backupRelativePath` 同为 `files/<relative>`；`existedBefore=false` 的旧包文件在清除/升级时按本工具文件处理，卸载会删除，不会残留旧 DLL。
- C# 的 DLSS5 manifest 只记录 pack 文件，不记录 ReShade 代理/INI；资产清除会按上述哈希校验流程清理这两类旧文件，不会把它们当成用户自己的 ReShade 保留。
- 已用 C# 形态的 manifest 做回归：REFramework 原位升级后卸载不留 `dinput8.dll`，DLSS5 清除只移除 pack 文件。

## 旧版（FrameGen-Manager / DLSSG-Manager）部署

当前版本**不读取**旧版的 `%APPDATA%\FrameGen-Manager\backups\<key>\manifest.json`（以及 legacy `DLSSG-Manager`）。因此：
- 旧部署文件与当前 pack 哈希有匹配时，显示 `InstalledWithoutManifest`（“已部署（无记录）”），只能重新部署，不能还原旧部署。
- 旧资产版本不同、文件哈希都不匹配时，显示 `NotDeployed`，但目录里其实有文件；此时直接部署会把旧部署文件当作“原件”备份，而不是恢复旧版真正备份的原件。
- 旧版 manifest 的字段（`game_dir`、`proxy_name`、`files[].deployed_sha256/original_sha256/backup_name/existed_before`）是可解析的，后续应增加一次性导入：把旧 manifest 和扁平 `.bak` 转成新的部署记录并校验原始哈希，再允许还原。导入前不能静默覆盖旧部署。

## 与其他流程的关系

- 资产更新在启动时一次性检测并处理；之后用户在各页面手动部署/更新单游戏，不会再触发全局清除。
- 清除完成后，游戏回到未部署状态，由用户手动点“部署”。
- 不自动结束游戏进程；检测到占用时直接失败并报告。
- DLSS5 只处理本工具记录过部署的游戏；用户自己安装的 ReShade 不在自动卸载范围内。

## 测试

- `fgm-infra` `asset_update_service`：指纹追踪、REFramework 自动升级并上报、升级失败上报且不保存指纹（下次重试）、DLSS5 清除保留 ReShade/REFramework、C# 形态 manifest 的升级与清除。
- `fgm-infra` `reframework`：原位替换、保留原始备份、清理新 pack 不再包含的旧文件。
- `fgm-infra` `deployment_engine`：有冲突的还原保留 `Partial` manifest，便于重试；升级替换旧 pack 文件不登记为用户文件，卸载后不残留；失败回滚只撤销本次写入。

## Electron/Rust 实现状态（2026-11-24）

- 启动后调用 `assets.reconcile`，先计算指纹（`backups/*/*/manifest.json` 的文件数、总字节、最新 mtime，加上当前内置 pack 的 id/version 列表）；与 `state/assets-fingerprint.json` 相同就跳过解析。程序升级导致内置 pack 版本变化时指纹也会变化，从而重新检测。
- 只有当前内置版本**高于**已部署版本时才处理（例如部署 0.4.2、内置 0.4.3），降级或同版本不处理。
- REFramework 直接调用 `ReframeworkService::upgrade_from` 自动原位升级：通过部署引擎写入新 pack、清理旧版本遗留文件、复用原始备份，并把 manifest 的 `PackVersion` 更新为新版本；成功后进入 `upgraded` 列表，弹窗告知旧 → 新版本。
- 帧生成、SM、DLSS5 进入 `cleared`，由启动时的自动清除处理；弹窗列出本地化资产名、旧 → 新版本和游戏目录，提示用户手动重新部署。帧生成被自动清理前会通过 `DeployPrefs`（`state/framegen-last-options.json`）保留上次选用的 `proxySlot` 与 INI 选项，重新部署时自动回显，且 `assets.reconcile` 会将清理/升级汇总写入 `fgm.log`。
- 有失败项时不保存指纹，下次启动重试；全部成功后才保存。REFramework 失败不阻塞其他资产的清除。
- 有冲突/残留时保留 manifest，列入失败列表；运行时目录和日志按各功能清理规则处理。
- ANR 是用户导入的外部包，不参与内置资产版本检查；但可在「资产管理」页通过 `anr.checkOnline` / `anr.download` 统一检查和下载最新在线包。
- 「资产管理」页通过 `assets.inventory`（只读元数据，不计算大文件 SHA-256）展示所有内置及已下载/导入资产的文件清单与版本号（其中原版 Smooth Motion `smooth-motion.rtx30` / `smooth-motion.rtx20` 标记为仅随包内置、不参与在线增量更新；帧生成 `framegen.sm86` 直连上游 `sdli1995/dlssg_for_sm86` GitHub Releases 抓包并执行 64 位 PE 校验、结构防线与 SHA-256 本地文件复用；FluxMotion `smooth-motion.fluxmotion` 直连 `XiaoQAQ10086/FluxMotion`；REFramework 直连 `praydog/REFramework-nightly` / `REFramework`），并将 DLSS5 拆分为独立「DLSS5 板块」（`dlss5.reshade`、`dlss5.gitc` 与渲染模型）；通过 `packs.check` / `packs.install` 并行检查并执行所有支持在线更新资产的增量更新，通过 `assets.revertPack` 独立回退至内置基线，更新或回退后自动再次执行 `assets.reconcile`。
