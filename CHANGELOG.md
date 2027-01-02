# Changelog

## 2.8.3

#  更新

- ******Frayxel 帧生成（FXFG）升级至上游 `0.9.2`**：三后端（D3D11 / D3D12 / Vulkan）跟进 Ranked Flow v6 分档光流、栏杆与细结构校正（Line Flow）、三后端 HDR 边缘保护与自动平移/按需合成优化
- **REFramework 每夜版内置基线升级至 `nightly-01482`**（`1.4.1482`）：每夜版通道老用户启动自动原位升级并保留原始备份，正式版通道不受影响
- **四大模式统一接入三层 PE 导入表智能代理推荐**：DLSS 帧生成、FXFG、Smooth Motion、ANR 部署时统一解析游戏主 EXE 与同目录本地依赖 DLL 导入表（含 D3D→DXGI 隐式加载链），优先避让已占用与易冲突槽位并自动选中高优先级可用入口，全部槽位被占时自动禁用部署防误写；修复 ANR 重复检查时的自身槽位误判冲突
- **精简界面与部署项**：移除各页面冗余的「启动游戏」按钮与后端启动逻辑、DLSS 帧生成部署弹窗冗余的「图形 API」下拉项以及 FXFG 部署弹窗冗余的红色提示


# 改进与优化

- **视觉层级全面梳理**：左侧参考侧栏退居轻质感辅助层，突出右侧主游戏卡片与操作按钮；全站页面主标题统一 `23px` 光学字号，关于页大版本号强化并去除双层卡片阴影嵌套
- **全页面与弹窗像素对齐**：修复打赏页副标题错位、关于页标题对齐、全局 `.hint` 间距污染，统一顶栏与日志工具栏 `32px` 高度、卡片按钮与图标钮 `28×28px` 尺寸以及 SM / FXFG / DLSS5 弹窗 `400px` 子网格对齐脊线
- **即时物理反馈与跟手弹簧动画**
- **修复扫描游戏按钮转圈遮挡文字问题**


**本次更新前建议先对已部署FXFG帧生成的游戏进行还原后更新**

## 2.8.1

#  更新

- ****全面适配 ANR `0.2.x`（SR 超分 + RR 光线重建 + FG 帧生成三合一）**：修复在线下载新版 ANR 后版本显示 `unknown` 的问题（兼容读取 `anr_package.json`、旧版 `nr_fg_package.json` 以及 tag/文件名回退）**

- **新增 ANR 部署配置弹窗**：部署 ANR（完整包与 Addon）时可直接配置 **DX12 超分方案**（ANR 超分 + 光线重建 / 仅帧生成保留原生 DLSS）、**最高帧生成倍数**（`2× / 3× / 4× / 6×`）与 **HUD 采样模式**（自动 / `backbuffer` 兼容模式），并在卡片徽章直观展示已选配置


**本次更新前请对已部署ANR帧生成的游戏进行还原**

## 2.8.0

#  更新

- **Frayxel 帧生成（FXFG）升级至上游 `0.9.0` 与新版 OptiScaler**：三后端（D3D11 / D3D12 / Vulkan）引入光流缓存与按需合成并增强 SDR 固定 HUD 轮廓保护；宿主 OptiScaler 改善多倍帧生成波动、RTSS（微星小飞机）兼容性与部分输入延迟；旧版 `0.7.5 / 0.8.1 / 0.8.3` 用户升级启动后自动安全清理旧部署并引导重新部署新版

- **新增 2027 元旦限定「Hello 2027」跨年贺卡彩蛋**：将于 **2027 年 1 月 1 日 00:00 ～ 1 月 7 日 23:59** 自动解锁
- 更新2027元旦祝福公告

**更新总结：元旦快乐！！！**

## 2.7.6

#  修复
- **开启DLSS5后再部署其他帧生成误报有冲突的问题**
- **修复多显卡场景下「显卡型号伪装」误伪装副卡的BUG**


**更新总结：修复了2.7.5及多显卡用户的BUG**

## 2.7.5

#  更新
- **Frayxel 帧生成** 跟进上游 **`0.8.3`**，新增支持 **平衡档（Balanced）** 预设
- **DLSS5 / ReShade Add-on** 内置基线跟进至 **`6.9.1`**
- **REFramework 每夜版** 内置基线跟进至 **`nightly-01481`**（`1.4.1481`）
- 同步更新全部第三方开源许可与组件声明（`licenses/`）

# 优化与改进

- 全面优化 Rust 后端扫描、单遍文件哈希写入、进程与引擎探测以及 Electron 前端渲染热路径，冷启动、切页与大游戏库滚动更轻快流畅
- 完善前后端契约校验与性能红线门禁，防止后续迭代性能劣化
- **修复多项旧版本无缝升级边界问题**
- **全面修复一批前后端细节 BUG**：补齐 ZIP 归档 CRC-32 与 ZIP64 校验、HTTPS 重定向防降级、INI 节名与全局键合并、弹窗键盘焦点循环与防重复提交、在线下载最后镜像防误触发低速熔断等


**本次更新前强烈建议使用一键还原，对所有部署过帧生成、DLSS5等游戏先进行还原后再进行升级！！！**

## 2.7.4

#  更新
- Smooth Motion部署时支持选择其他代理入口
- FXFG跟进上游Frayxel 0.8.1

## 2.7.3

# 修复
- **修复 Frayxel 帧生成部署后立即点击「还原」提示成功但界面按钮未变回「部署」的缓存刷新 BUG**：将 `frayxel.deploy / updateConfig / restore` 纳入模式缓存失效列表，并让 `markModesDirty()` 立即清空 `gameModes` 内存缓存，确保任意时间间隔内还原/修改配置后卡片状态与按钮立刻刷新
- **补充 Frayxel 部署弹窗醒目反作弊红字警示**：明确提示 Frayxel 属于 OptiScaler DLL 注入方案，严禁用于带内核反作弊的网络游戏（如原神 / 星穹铁道 / 绝区零等触发 `Illegal tool detected / 6,4,2502` 的游戏），并指引误部署后点击「还原」并重启电脑恢复

## 2.7.2

#  修复
- 修复部分Win10用户安装时报错的问题：内核改为静态链接运行库，裸机 Win10 无需预装 VC++ 运行库即可直接启动。原生插件现直接解包在安装目录，不再每次启动往系统临时目录释放临时文件，避免被杀毒软件拦截/截断，同时加快启动速度
- **修复显卡型号伪装在更新驱动或显卡实例路径变更后进入死锁的问题**（无法应用也无法恢复，GitHub #15）：老用户升级打开后会自动检测并清理失效的旧实例记录，自动解除死锁，无需手动删除配置文件
- **修复多页面点击「扫描游戏」无反馈的问题**


**更新总结：殴打一些遗留的历史BUG、建议及时更新**

## 2.7.0

#  更新
- 新增**Frayxel帧生成**！**不限显卡型号、无需游戏原生支持DLSS or FSR**均可使用！持 DX11 / DX12 / Vulkan游戏使用。支持部署2-6倍多帧生成。更详细的信息请参见[Frayxel](https://github.com/shiquc/Frayxel-Frame-Generation)


**重磅更新：Frayxel帧生成不受显卡型号限制均可使用！但因为是Opti注入式因此网络多人在线游戏有反作弊程序的游戏依然无法使用！**

## 2.6.14

#  更新
- Smooth Motion跟进上游pipotoufikxyz-lgtm/dlssg_for_sm86-MFG-version到**SmoothMotion 3.0.0 Fix 40**详细的更新日志请参见上游
- 升级渲染EXE目录识别准确度


# 修复
- 从旧版本升级上新版本后软件无法识别出旧版本部署DLL的问题


**关于软件更新：为避免不必要的BUG建议每次软件更新前先进行一键还原**

## 2.6.13

# 更新

1. 内置 FluxMotion 基线版本升级至最新 `v0.1.5-preview`

# 修复

1. 修复部署 FluxMotion 后在《荒野大镖客 2》等游戏中不生效的问题

## 2.6.11

【更新】
1.Smooth Motion 提供两种项目的选择：补回2.6.10移除的pipotoufikxyz-lgtm/dlssg_for_sm86-MFG-version，现在可以自由选择Fluxmotion与原来的项目

## 2.6.10

【新增】
1. 内置 DLSS5 ReShade 资产升级至官方 6.9.0 Add-on，与 GITC Uplift 2.1.0 同步随包内置
2. 支持 ReShade 与 GITC Uplift 直连上游在线增量更新：
   - 资产管理页新增独立「DLSS5 板块」，将 ReShade、GITC Uplift 与 DLSS5 渲染模型拆分为独立卡片，支持分别查看版本与文件清单、单独在线增量更新以及单独一键回退至内置版本
   - 更新 ReShade 时仅下载单个官方安装包，在隔离暂存目录内静态提取并校验 64/32 位 DLL（不运行远程 EXE），100+ 个着色器与未变更组件 100% 本地复用；更新 GITC Uplift 时自动校验 SHA256SUMS.txt 并支持国内镜像竞速

【改进与修复】
1. 优化旧版 6.8.0 升级至 6.9.0 时的 DLSS5 资产对账清理：自动校验并清除旧版受管 ReShade 代理与 GITC 文件（部署前已有自装 ReShade 则恢复原备份，用户手动改过的文件报冲突保留），同时保留 ReShade.ini 快捷键与自定义设置，引导重新部署新版 6.9.0

**本次更新总结：滚木**

## 2.6.9

【新增】
1. 新增「资产管理」板块：集中展示所有内置与已下载/导入资产（帧生成、Smooth Motion、REFramework、DLSS5、ANR 帧生成、DLSS5 渲染模型）的版本号、来源状态、文件数与占用大小，支持原地展开完整文件清单与一键打开目录
2. 支持在线增量更新与统一管理：顶部新增「检查全部更新」与「一键全部更新」，已在线更新的内置资产包支持一键安全回退至软件内置基线版本
3. REFramework 新增「每夜版（通用·推荐）」与「正式版（官方稳定版）」双通道切换

【修复】
1. 修复部分 UE5 DX12 游戏（如《泰坦之旅 2》）在卸载并重新部署 DLSS5 后，因残留 ReShade `dxgi.dll` 被误判为“其他程序”而自动追加 `d3d12.dll` 导致双 ReShade 冲突并报错“需要 DX12 电脑”的问题；后端同步新增同目录双 ReShade 硬拦截，并修复游戏运行期改写自建 `ReShade.ini` 后重新部署导致卸载残留的问题
2. 加固上游资源包在线更新的结构安全防线：隔离暂存、64 位 PE 文件头与核心文件契约校验，上游出现重大结构变更或不兼容版本时零损坏中止并保留当前可用资产

**本次更新内容总结：修复一些BUG、解决提出问题的用户、更新最新的版本号**

## 2.6.8

【新增】
1. Smooth Motion 底层全面切换为开源 64 位 2x 帧生成引擎 FluxMotion（界面名称保持 Smooth Motion）
2. 全模式页面新增「一键还原」功能：
   - 点击即可按游戏或按项目勾选批量还原（支持帧生成、Smooth Motion、DLSS5、ANR、REFramework 及显卡型号伪装），默认全选且支持自由勾选单项

【安全与修复】
1. 显卡型号伪装安全加固并解决部分机型异常黑屏隐患
2. 优化软件冷启动流畅度与响应速度
3.殴打一些BUG

【改进】
1. Smooth Motion 兼容性与说明面板升级：
   - 建议驱动版本更新为 621.47（不设驱动版本硬限制，只需驱动支持 Smooth Motion 即可）
   - 明确以是否 RTX 20 / 30 系显卡展示支持状态，当前为实验性项目（仅在 RTX 30 系 + 621.47 通过验收，RTX 20 系未实测），并新增 GitHub Issues 与 QQ 群反馈入口

**建议本次更新前，对已部署Smooth Motion功能的游戏请先关闭此功能！！！**

## 2.6.7

【修复】
1.补齐全部 22 个核心 ErrorCode 及桥接/提权错误的前端本地化与上下文原因解析，清理更新检查/下载提示及多页面启动提权等位置的英文错误码直出
2.修复目标游戏目录已被移动或删除后关闭/还原 Smooth Motion 触发 FileNotFound 报错的问题：目标目录不存在时自动跳过磁盘文件清理并移除残留 smooth-motion 清单，保证驱动开关可正常关闭

【改进】
1.Smooth Motion 页面兼容性与说明面板补充 NVIDIA 显卡驱动版本限制提醒：明确要求驱动版本必须为 616.64 或 617.42，当前驱动不符合要求时显示醒目风险提示

**建议部署帧生成后请使用游戏官方启动器启动游戏，软件内启动游戏可能出现报错**

## 2.6.6

【修复】
1.修复A卡i卡不显示显卡名称及驱动版本的问题
2.DLSS5代理入口随图形API动态联动，只显示合法选项
3.后端校验与前端错误提示补齐

## 2.6.5

1.殴打一些bug

## 2.6.4

### 修复与安全加固

- **修复 ANR 帧生成部署后无法还原的问题**：ANR 还原改为采用受控强制还原策略并校验 `OptiScaler` 运行期产物，解决游戏运行后因 `OptiScaler.ini` 发生改写而导致还原陷入 `Partial` 状态死循环的问题；补充还原前游戏进程运行检测、冲突/警告详情弹窗反馈以及 `nr_fg-*.log` / `anr-vkloader.dll` / 自有空目录清理，同时修正前端 `partial` / `conflict` / `outdated` 状态标签展示。
- **加固 DLSS 帧生成还原流程与错误诊断**：帧生成还原前增加渲染进程运行中校验（拦截运行中直接删写引发的权限报错与半残状态），补全 Windows 文件共享锁定错误码（`os error 32 / 33` → `FileLocked`）映射，并为 `GameRunning`、`FileLocked`、`ManifestMissing` 及非微软商店目录的 `AccessDenied` 补充包含具体文件路径的本地化错误提示。
- **改进游戏库扫描的渲染 EXE 与目录识别**：扩充启动器、反作弊引导、崩溃上报及内嵌浏览器进程排除规则（覆盖 `start_protected_game`、`vconsole`、`bootstrap`、`dowser`、`crashhandler`、`crashpad`、`bugsplat`、`zfgamebrowser`、`qtwebengineprocess`、`touchup`、`cleanup` 及 `__Installer` / `Launcher` / `CrashPad` 等目录）；为 `bin\x64`、`x64`、`win_x64` 等目录加权，对全量候选项检查 PE 导入表并显著降低非 3D 导入 GUI 启动器与小于 2 MiB 根引导程序的权重，避免误将启动器 EXE 识别为游戏主程序（已缓存游戏可通过“扫描游戏”刷新）。
- **完善代理入口识别逻辑与一致性**：`ProxyStatus` 与 ANR 后端统一复用微软模块判定并补充 `040904E4`、`04090000`、`000004B0` 等版本信息回退代码页；补全无清单场景下对 `REFramework` 与 `anr-fg/current.json` 的代理识别；现代 Rust `dlss5` 清单已明确记录代理槽时，不再将同目录第三方 ReShade 模块误归属为 `DLSS5`；调整英文界面 `proxyOwnerOther` 文案为 `Other program`。
- **显卡名称伪装注册表写入安全加固**：通过 `AclGuard` 与 `WritableKey` 的 RAII 生命周期管理，在修改 `HKLM` 显卡注册表键前快照原始 `Owner`、`DACL` 与 `SE_DACL_PROTECTED` 保护位，写入关闭句柄后自动恢复原始 DACL 并通过 `SeRestorePrivilege` 将所有者还原为 `NT AUTHORITY\SYSTEM`；`Control\Class` 与 `Control\Video` 辅助键值改为只更新已存在的支持类型（`REG_SZ` / `REG_EXPAND_SZ` / `REG_BINARY`）并严格保留原值类型。

### 文档与界面更新

- 同步更新中英文 `README` 文档与模式说明，替换过时的功能列表、资产版本号、游戏库支持范围及上游致谢信息。
- 更新 `docs/images` 下的实机界面截图（含帧生成、Smooth Motion、DLSS5 / ReShade、ANR 帧生成与关于页）。

## 2.6.3

- **修复界面渐进花屏问题**：Electron 主进程默认关闭 GPU 硬件加速改走纯软件合成（可用 `FGM_GPU=1` 覆盖），根治 NVIDIA 驱动全局锐化/MFAA/FXAA 与 Windows MPO 局部重绘导致的界面“不动鼠标或动鼠标慢慢变花”问题，同时消除 Chromium GPU 子进程的内存/显存开销。
- **更新弹窗 GitHub 风格 Markdown 渲染**：新增防 XSS 的 GitHub 风格 Markdown 渲染器，正确排版标题、多级列表、加粗/斜体/删除线、行内代码、代码块、引用、分隔线与安全 `https://` 外链；超长更新日志在弹窗内独立平滑滚动，绝不截断。
- **升级内置 REFramework 资产至最新每夜版**：跟进上游 `praydog/REFramework-nightly` **`nightly-01466`**（`898a2848404dd38e103099e07f9bd23300672d5d`，pack 版本 `1.3.0`），老用户升级后启动自动原位升级已部署游戏并保留原始备份；同步补齐在线增量更新对上游归档包配合远端 `pack.json` 的支持。
- **修复 RE Engine（卡普空）游戏删除 `dinput8.dll` 后不自动补装的问题**：改为以磁盘上 `dinput8.dll` 是否实际存在为判断依据，手动删除 `dinput8.dll` 或卸载重下游戏后再次部署时自动重新安装（已有 `dinput8.dll` 仍跳过不覆盖）。
- **修复游戏列表路径斜杠混用与大小写不一致问题**：新增基于 Win32 `FindFirstFileW` 的路径规范化（统一 `\` 分隔符、大写盘符并还原磁盘真实大小写，不展开 8.3 短名、不跟随符号链接以保持备份键稳定），并对旧版缓存 `library.json` 在首次启动时自动自愈写回。

## 2.6.2

- 新增在线增量资产包更新引擎（`packs.json`）：支持帧生成（`framegen.sm86`）、Smooth Motion（RTX 30 / RTX 20）与 REFramework 的在线检查与文件级差量下载，按 SHA-256 复用本地未变动文件、全量校验后原子激活并自动触发游戏库对账与旧版本清理。
- 强化跨版本大更新安全门控与引导：上游资产包要求更高主程序版本（`minAppVersion`）、不兼容 `schemaVersion` 或包含远程 `runInstaller` 时，严格拒绝下载零落盘，并通过启动后弹窗 + 顶部横幅提醒用户升级软件版本。
- 优化游戏库扫描与性能体验：过滤 Steam 及本地扫描中的常见非游戏工具/启动器（OBS Studio、Wallpaper Engine、Lossless Scaling、Battle.net / 暴雪战网等）；DLSS5 页面改为单次批量 IPC 检测（`dlss5.inspectMany`），消除启动与切换时的逐游戏 IPC 往返并补充诊断信息与冲突样本日志。
- 修复稳定性与工程细节：修复游戏封面离线/网络失败缓存 TTL 未生效（24 小时重试）问题；为结构化日志写入加并发互斥锁；拆解超长模块并强化 CI 资产包清单校验。

## 2.6.1

- 修复部分用户部署 DLSS5 后执行还原仍提示“已部署”并无法重新部署的问题：无清单卸载增加对旧版 GITC 专属文件（`gitc-uplift*`、`Uplift.fx`、`UpliftMask.fx`）的清理；对工具新建且在游戏运行期被 ReShade 改写的 `ReShade.ini` 卸载后不再保留 `Partial` 清单；状态探测在包定义含 GITC 专属条目时不再因剩余用户自定义 ReShade shader 误报 `InstalledWithoutManifest`；前端仅在 `installed` 状态锁定安装按钮。

## 2.6.0

- 跟进上游 `dlssg_for_sm86` **0.4.3-bugfix2** 内置帧生成资产包更新（修复 `0.4.3-bugfix` 导入库符号回归问题，详见 https://github.com/sdli1995/dlssg_for_sm86 ）。
- 修复多编号修补后缀（`-bugfix2`、`-hotfixN`）版本排序问题，确保 `0.4.3-bugfix` / `0.4.3` 及更早版本用户启动自动触发升级清理并保留原有备份。
- 新增源码侧 500 行 CI 硬上限门禁（`build/verify-rust-electron.ps1`）。

## 2.5.4

- 跟进上游 `dlssg_for_sm86` **0.4.3-bugfix** 内置帧生成资产包更新（详见 https://github.com/sdli1995/dlssg_for_sm86 ）。
- 优化旧版升级体验：兼容 `-bugfix` 后缀版本比对，启动自动对账清除 `0.4.3` / `0.4.2` 及 C# `2.x` 遗留部署并清理 `dlssg_sm86\jit` 运行时缓存目录。
- 修复 DLSS5 部署后帧生成等页面将 DLSS5 ReShade 代理误判为“其他程序”的问题，支持准确识别 `DLSS5`。

## 2.5.3

- 修复修改显卡名称时在默认 Windows 系统权限下报 `AccessDenied` / 写权限被拒绝且不生效的问题：具备管理员权限时自动为目标显卡实例键授予写权限并重试写入；写入或校验失败时回滚临时 `manifest.json`，并补充本地化错误提示与防连点保护。
- 加固 UAC 提权子进程与全链路崩溃日志：提权进程禁用硬件加速并等待 `app.whenReady()` 后再执行原生调用，改用 PowerShell `-EncodedCommand` 传递参数避免空格/中文路径截断；主进程、渲染进程、子进程崩溃及提权失败原因均写入 `fgm.log`。
- 补强更新弹窗网盘按钮：捕获 `openExternal` 异常并弹窗提示，Windows 下增加 `rundll32.exe url.dll,FileProtocolHandler` 兜底打开浏览器。

## 2.5.2

- 新增零配置多源游戏库扫描：支持 GOG、Ubisoft Connect、EA App / Origin、Riot Games、Battle.net、Tencent / WeGame 与 miHoYo / HoYoverse 注册表/清单，以及系统卸载表、桌面/开始菜单快捷方式、本机 NVIDIA App 游戏索引（只读复用）和二级分类/盘符根目录扫描，配合游戏特征门禁防止普通桌面软件误报。
- 修复其他硬盘上的 Steam 游戏漏扫问题：同时解析 `steamapps\libraryfolders.vdf` 与 `config\libraryfolders.vdf`（自动剥离 UTF-8 BOM 并兼容旧版数字键），并自动补扫各磁盘下的常见 Steam 库目录。
- 优化图形 API 识别、渲染 EXE 定位与代理选择：增强 `ReShade.log`、`D3D12Core.dll`、子目录与 PE 3D 导入识别，支持保存手动选择的图形 API；`RenderExeSelector` 增强 `Binaries\Win64` 与 PE 3D 导入加权；DLSS5 详情页不再把 `Unknown` 静默按 DX12 处理，并自动避让已被占用的代理槽。
- 优化 Xbox / 微软商店游戏权限处理：帧生成、DLSS5、ANR 的部署与还原遇到 `AccessDenied` 时支持按需触发 UAC 提权并给出明确提示。
- 补齐诊断日志与诊断包：`deploy` / `dlss5` 结构化日志与诊断 `summary.json` 补充 GPU HAGS、游戏库列表、API、代理模块、热键与告警详情。
- 修复与性能优化：修正 `weGame` 来源标签为 `WeGame`；优化冷启动主线程卡顿（就地刷新状态徽章、提升 `UV_THREADPOOL_SIZE`、减少 `fitText` 强制重排）并修复 GDI+ 图标提取 `GDI+ startup failed` 报错。

## 2.5.1

- 优化软件内自动更新：下载期间锁定防误触关窗、区分主动取消与异常报错；新增竞速选线、32 KB/s 低速熔断自动换源及本地已校验安装包复用。
- 优化游戏封面加载：封面请求改用短超时 WinHTTP 并优先拉取 Steam CDN 图片直链，修复离线预加载误锁失败缓存问题，兼容新版 Steam 哈希子目录，支持本地图标秒出与在线封面静默升级。
- 性能优化与长期可维护性改进：Electron 侧实现页面按需懒加载、移除 30 秒空轮询、最小化清理闲置缓存与卡片 `content-visibility`；Rust 侧新增 `SettingsStore` 内存缓存并拆分超长模块，前端抽取公共弹窗组件 `modal.js`。

## 2.5.0

- 跟进上游 `dlssg_for_sm86` **0.4.3** 帧生成资产包：内置 `dlssg_sm86/rr/` 光线重建内核与优化后的超分/插帧内核，从 0.4.2 升级启动时自动对账清理旧部署并引导重新部署。
- 部署弹窗与后端校验新增 0.4.3 选项：生成帧倍率新增 `5X`（XeSS 自动钳制为 `4X`）、新增 DLSS/XeSS 加速模式（`Quality` / `Performance`）、超分辨率新增 `Auto-PERF` / `Auto-INT8` / `M-PERF` / `L-PERF`，以及 `[RayReconstruction] Mode`（`Off` / `Performance` / `Mixed`）。
- 安全加固与 Bug 修复：修复 PE 版本信息字符串长度截半、GDI+ 结构体对齐、协议启动注入、ZIP 解压边界与 NVAPI 并发锁；加固 Electron `openExternal` / 导航拦截 / 提权参数校验 / 反馈日志路径校验；修复反馈已读同步、DLSS5 热键监听泄漏、Smooth Motion 状态索引与语言切换刷新。
- 前端体验与门禁收口：修复浅色模式滚动条隐形、`.gp-cancel` 样式冲突、DLSS5 游戏墙独立滚动、日志页级别筛选/搜索/复制与自动滚底，并落地 Electron 真实文件行数门禁。

## 2.4.22

- 修复还原存在冲突时仍提示成功、游戏目录文件未清理的问题：还原后读取 `conflicts`/`warnings`，弹出“还原未完成”窗口列出具体文件，并提供打开游戏目录入口。
- 还原日志记录目标目录、还原/删除数量、冲突/警告数量及前三个冲突路径，便于定位被其他 Mod 修改的文件。

## 2.4.21

- 修复启动需要管理员权限的游戏（如《鸣潮》）时只弹出红色 `Internal`：CreateProcess 返回 740 时自动通过 ShellExecute `runas` 触发 UAC；用户取消授权时显示需要管理员权限的本地化提示。

## 2.4.20

- 修复升级后仍反复提示“有更新”：更新检查缓存现在会校验 `current_version`，旧版本写入的缓存不再被新版本复用。
- 修复 Win10 拖动窗口残影：Win10 不再使用 `SetWindowRgn` 圆角裁剪，保持方角；Win11 继续使用 DWM 圆角。

## 2.4.18

- 修复帧生成已部署时，Smooth Motion 页面误显示“Smooth Motion 已开启”的文案逻辑：冲突徽章和禁用按钮提示改为“冲突：帧生成已开启”。
- 修复 Win10 拖动无边框窗口时的残影：手动拖动期间临时移除 `SetWindowRgn` 圆角区域，拖动结束后恢复；Win11 的 DWM 圆角路径不受影响。

## 2.4.17

- 修复 Win10 深色主题下无边框窗口四周出现浅色/白色描边：窗口背景跟随设置/系统主题，主题切换时重新应用圆角 region 并触发整窗重绘。
- 修复还原时 `AccessDenied`（os error 5）：还原、覆盖和删除前清除目标文件/目录的 Windows 只读属性；失败日志附带具体文件路径。

## 2.4.16

- 封面改为一次批量本地预加载：一次 IPC 读取游戏库/Steam 缓存/C# 缓存/EXE 图标，不再逐张请求，封面随首屏秒出。
- 移除封面加载的逐张 60ms 等待和 Rust 全局串行锁；只有 GDI+ 图标提取保留锁，缺失封面仍按 4 并发懒加载。
- `gameModes` 结果按游戏库签名缓存到 localStorage：启动先用缓存显示部署状态，后台 NVAPI 返回后结果不变则不再重渲染，消除第二拍闪动。
- 启动首屏只等待 paths、游戏库和设置；GPU 与 GPU 伪装异步加载后刷新对应面板，不再阻塞游戏卡片。
- 加入单实例锁：重复启动会聚焦已有窗口；关闭窗口/退出改为立即结束进程，修复关闭后反复打开偶尔卡 6–10 秒的问题。

## 2.4.15

- DLSS5 不再内置 534 MB 渲染模型：安装包移除 `nvngx_dlssnr.dll`，改为在 DLSS5 页导入任意 DLL；模型库支持导入多个模型、下拉选择、删除、打开目录，缺少模型时红色提示并引导网盘下载。
- DLSS5 模型下载拆分为“夸克网盘下载”和“百度网盘下载”，并说明可以导入其他来源的渲染模型；即使没有导入模型也保留选择器，导入后显示 DLL 名称。
- 部署时把导入模型写入 `GITC-Uplift/nvngx_dlssnr.dll` 并纳入 manifest；还原/卸载按哈希删除或恢复模型。无 manifest 卸载也会移除该路径下的模型。
- 旧版已内置模型的用户升级时，在资产更新清除前自动把游戏目录里的模型迁移到模型库；迁移只执行一次，用户删除后不会再次自动恢复。
- 修复 C# 2.x DLSS5 卸载后 ReShade 代理/INI 残留：卸载时按 bundled ReShade 哈希校验并清理。
- 修复已卸载游戏的失效 manifest 导致每次启动提示“旧部署未能清除”：目标目录不存在且游戏不在库中时自动清理 manifest、备份、锁和 SM profile；离线游戏保留并在下次启动重试。
- GPU 名称、驱动记录等长文本徽章按宽度自动缩小字号，保持单行、完整显示且不溢出卡片；DLSS5 可部署显卡标注为 RTX 20/30/40/50 系。
- 更新器下载前并发探测各线路前 2 MB，选择最快线路并保持，不再因速度中途换线；便携版下载完成后可点击“运行安装程序”，安装版自动运行，失败时可重试。

## 2.4.14

- 修复暗色主题下设置开关轨道与卡片背景对比度过低、开关状态难以辨认的问题：关闭态改用深灰蓝轨道加描边，滑块改为纯白并加强阴影。
- README 移除架构约束段，新增“技术栈”说明与 Rust / Electron 徽章，明确当前版本由 Rust 核心 + Electron 界面构建。
- GitHub 语言统计排除冻结的 C# / .NET 2.x 对照树，仓库主语言显示为 Rust。
- 发布流程改为同时发布根目录 `update.json`（Rust + Electron 客户端）和 `docs/update.json`（C# 2.x 旧客户端）；更新日志按维护者提供的文本原样发布。

## 2.4.13

- 修复超长游戏名在帧生成 / DLSS5 部署弹窗中换行撑高标题；标题单行省略，鼠标悬停显示完整名称。
- 卸载器在删除文件前结束 Electron 与旧 C# 进程，并清理 `%APPDATA%` 下 Electron 配置目录、`{app}\data`、日志和 `%TEMP%\FrameGen-Manager-Next` 更新暂存；卸载结束后自动删除已空的安装目录，避免留下空文件夹。
- 公告栏恢复默认展开；用户手动收起后按当前公告 ID 记忆；发布新公告时重新默认展开。
- 修复 DLSS5 有 pack 文件但 manifest 缺失（或被标记 Restored）时显示为“未部署”：现在识别为“已部署（无记录）”，并支持无 manifest 卸载匹配文件。
- 补齐部署弹窗长路径换行、已移除游戏数量为 0 隐藏、资产弹窗游戏名/封面等 2.4.12 修复的最终安装包。

## 2.4.12

- 修复 C# 2.x 升级后 DLSS5 残留：资产清除时识别 C# manifest，额外校验并删除旧 ReShade 代理（dxgi / d3d9 / d3d10 / d3d11 / d3d12 / opengl32 / vulkan-1），旧 `ReShade.ini` 先备份到 `state/legacy-dlss5/` 再清理，同时删除 `ReShade.log`、`ReShadePreset.ini`；哈希不一致的 ReShade 会保留，避免误删用户自己的版本。
- 资产更新弹窗不再显示 pack 版本号（包括错误的 `6.8.9`），只显示受影响资产和游戏。
- 资产更新弹窗改为显示**游戏名 + 游戏封面**，不再列出目录路径；失败项也使用游戏名和封面。
- 公告栏默认展开；用户手动收起后按当前公告 ID 记忆，下次启动保持收起；发布新公告时重新默认展开。
- 修复游戏库“已移除的游戏”按钮在数量为 0 时仍显示 `(0)`：数量为 0 时直接隐藏，只有存在隐藏游戏时才显示数量。
- 帧生成 / DLSS5 部署弹窗加宽，目标路径改为完整换行显示，不再被省略号截断或溢出弹窗。
- 修复 DLSS5 已存在文件但无 manifest 时被误判为“未部署”：识别到任意 DLSS5 pack 文件即显示“已部署（无记录）”，并支持无 manifest 卸载匹配文件。
- 卸载器会在删除文件前结束 Electron/C# 进程，并清理 `%APPDATA%` 下的 Electron 配置目录、`{app}\data`、日志和暂存目录，避免残留文件与空目录。

## 2.4.11

- 新增公告系统：应用启动并确认已是最新版本后，首次显示公告弹窗；每个公告 ID 只自动弹出一次，关闭后记录到 `config/app.json` 的 `announcementSeen`。程序更新完成并重启、确认最新后会正常弹出。
- 新增顶部“公告栏”：显示最新公告日期、标题与摘要；“公告时间线”按发布时间倒序展示全部历史公告，可点击旧公告查看详情，关闭后回到时间线。
- 公告按 `publishedAt` 自动取最新一条；新增公告只需在 `ANNOUNCEMENTS` 数组追加对象，历史会保留。公告栏可临时隐藏，下次启动恢复。
- 关于页新增“作者媒体账号”：B 站与抖音高清矢量图标（Simple Icons 官方图形），点击使用系统浏览器打开作者主页。
- 公告正文支持 `**重点内容**` 加粗、可点击的 GitHub/夸克/百度网盘链接，以及按宽图/竖图分别排版的两张账号截图；图片保留原始比例并带说明。
- 公告弹窗会自动避让资产更新/软件更新弹窗，不会与其它弹层叠加。

## 2.4.10

- 修复窗口变窄时顶栏“打赏赞助”被裁切、导航文字与语言选择器重叠：导航条现在在品牌与语言框之间独立滚动，不再溢出到语言选择器。
- 顶栏按宽度逐级收紧：≤1450px 缩小导航间距和按钮内边距；≤1320px 隐藏导航图标和“语言”标签；≤1200px 隐藏品牌文字，只保留图标和版本；≤1120px 进一步缩小导航字号，保证七项导航与主题/语言/窗口按钮不冲突。
- 切换页面时自动把当前导航项滚动到可见区域。

## 2.4.9

- 新增暗色主题：默认跟随 Windows 的浅色/暗色设置；顶栏日月按钮可快速切换浅色/暗色，关于页新增“跟随系统 / 浅色 / 暗色”三档选择并记忆。
- 暗色主题覆盖面板、弹窗、表单、按钮、徽章、状态色、导航、滚动条和资产更新提示；正文与次要文字对比度约 14:1 / 7:1，强调色和状态色均在 6:1 以上。
- 升级时把旧版默认的 `theme=light` 一次性迁移为“跟随系统”；显式选择浅色或暗色的新配置保持不变。

## 2.4.8

- 帧生成部署详情新增“更改目标 EXE”：可选择 Steam 实际启动的游戏 exe，把代理 DLL 部署到它所在目录；更改前要求先还原现有部署，避免旧目录残留。
- 手动添加游戏或更改目标 EXE 时，如果选的 exe 位于 Steam 库，会自动关联 Steam AppID；界面启动按钮改用 `steam://rungameid`，不再直接启动 exe，避免 Steam 游戏显示离线。
- 目标 EXE 切换会拒绝在已有帧生成、Smooth Motion、DLSS5 或 ANR 部署时直接切换，需先卸载/还原，防止旧目录变成无法管理的残留；本工具安装的 REFramework 会在切换时自动移除，下次部署重新安装。

## 2.4.7

- 修复 DLSS5 修改 ReShade 覆盖层快捷键后，退出详情再打开仍显示 Home：游戏运行或 INI 被占用时排队的快捷键现在会被状态查询读取并立即显示，同时提示“已排队，游戏退出后写入”。
- 主界面恢复后每 30 秒处理一次快捷键队列；直接写入成功时会清除同一目标的旧排队值，避免旧快捷键稍后覆盖新选择；兼容 C# 2.x `hotkey-queue.json` 的 `targetDirectory` 字段，升级后旧的排队键继续生效。
- 检查 REFramework 每夜版：上游最新仍为 `nightly-01451` / `22c713c`，与内置 `dinput8.dll`、revision 文件逐字节一致，本次无需更新资产。

## 2.4.6

- 资产升级审计：DLSS5 资产更新只清除 pack 文件，保留 ReShade 代理与 `ReShade.ini`，并且不再连带卸载 REFramework，避免同一次对账中 REFramework 刚升级又被 DLSS5 清除删除。
- 部署引擎修复：升级替换旧 pack 文件时不再把旧文件登记为“用户原件”，卸载会正常删除，不会残留旧 DLL/旧配置；已是最新内容的文件跳过重写。
- 部署失败回滚只撤销本次实际写入的文件；完整回滚后恢复旧 manifest 和旧版本号，REFramework 自动升级遇到文件占用等失败时下次启动仍会重试，不会停在错误的“已升级”状态。
- REFramework 自动升级前按游戏库中的渲染 EXE 检查游戏是否运行；补充 C# 2.x manifest 的升级/清除回归测试。

## 2.4.5

- 修复从 C# 2.x 升级后游戏库空白：读取旧版 `library.json` 的 `scanned`/`manual` 结构并迁移为 Rust 缓存，保留手动添加、已移除、忽略列表和目标 EXE 覆盖；首次启动被隔离为 `library.json.bad` 的旧缓存也会恢复并另存 `library.json.csharp.bak`。
- 列表统一应用目标 EXE 覆盖，部署时使用旧版记录的目标目录；修复部分游戏“新版部署无效、旧版生效”的目标目录错位问题。
- 应用可执行文件的版本信息、关于页版本和反馈请求 User-Agent 改为读取构建版本，不再固定显示 `2.4.0`。
- DLSS5 内置资产更新到 GITC Uplift 2.1.0（pack 6.9.0）：更新 64/32 位 addon 与 helper，Shaders 和 `nvngx_dlssnr.dll` 未变；已部署的 DLSS5 会按资产更新流程清除并提示重新部署。

## 2.4.4

- 目标文件被占用时使用 Inno 的 `restartreplace`：安装继续完成，被占用的文件在重启后替换，不再弹出 `MoveFile` 错误并中断安装。
- 保持 2.4.3 的安装顺序：不预删除现有安装，失败不会破坏旧程序；旧 C# 文件仍在安装成功后清理。

## 2.4.3

- 安装失败不再破坏现有安装：移除安装前的 `*.dll`/`*.json` 通配删除；旧 C# 可执行文件和 `WebAssets`/`Assets`/`runtimes` 改为安装成功后再清理。之前升级失败回滚时会删掉现有程序的 DLL，看起来像“安装到一半把自己删掉了”。
- 运行中检测同时覆盖旧版 `FrameGenManager-Next.exe`，避免旧版提权进程占用文件。
- 保留 2.4.2 的安装目录页、DELETE 预检、只读清理、安装日志，以及 2.4.1 的 REFramework 1.2.0 自动升级。

## 2.4.2

- 安装器始终显示“选择安装位置”页：升级时也能改到其他磁盘；此前升级会隐藏该页并沿用旧目录。
- 安装前改用 `DELETE` 访问探测已存在文件，能提前发现“可写但无法重命名”的文件锁定/ACL 问题（即 MoveFile 错误 5）。
- 2.4.1 的全部内容：REFramework 内置资产 nightly-01451（pack 1.2.0）自动原位升级；帧生成/SM/DLSS5 清除旧部署并提示重新部署；安装器只读清理、运行中检测、目录可写预检和安装日志。

## 2.4.1

- REFramework 内置资产更新到 `nightly-01451`（pack 1.2.0）；已部署的 REFramework 在启动时自动原位升级，先移除旧版本文件再安装新版本并保留原始备份，弹窗告知旧 → 新版本。
- 帧生成、Smooth Motion、DLSS5 的内置资产有更新时仍自动清除旧部署，弹窗列出资产名称、旧 → 新版本和受影响的游戏，提示手动重新部署。
- 安装器加固：安装前检测程序是否在运行、清除旧文件只读属性、校验安装目录和现有文件可写；失败时显示具体路径和处理建议，安装日志写入 `%TEMP%\Setup Log *.txt`。

## 2.4.0

- 修复普通权限下显卡型号伪装/还原提示“还原不了、伪装不生效”：应用/还原自动弹出一次 UAC，以无窗口的自身进程写入 HKLM；取消授权不会改任何名称。
- 伪装名称同步写入 Enum `DeviceDesc`、显示类 `DriverDesc` 和 `Control\Video` 的 `DriverDesc`/`AdapterString`/`ChipType`；还原全部写回，仍需重启后任务管理器才刷新。
- 卸载时询问是否删除 `%LOCALAPPDATA%\FrameGen-Manager-Next`（默认保留备份），始终清理 `%TEMP%\FrameGen-Manager-Next`。
- 更新说明过长时使用更高的滚动区并常显滚动条，不再看起来像被截断。
- 内置资产升级完成后数量会递减，没有剩余项时自动关闭弹窗。

## 2.3.9

- 封面优先使用本机资源：复用 C# 版本的 `<appid>_2x.jpg` 缓存、Steam `appcache/librarycache`、`userdata/*/config/grid`（跨用户选最新、优先 2x），Steam 目录识别失败时回退到注册表定位；新增关于页“只使用本地封面”，开启后完全不访问网络。
- 修复 `showCovers=false` 未被读取的问题。
- 帧生成页不再显示 RTSS/微星小飞机注入提示（仅 Smooth Motion 页保留）。
- 修复 HAGS 重启后仍显示“待重启生效”：修正 `D3DKMT_ADAPTERINFO` 的 LUID 对齐；只有 `HwSchMode` 在本次开机后写入时才判为待重启，重启后按已开启处理。
- 显卡伪装同时写入显示类 `DriverDesc`，使任务管理器/设备管理器在重启后显示伪装名称；仅改 `DeviceDesc` 时软件内会立即变化，任务管理器仍可能显示驱动原名。
- 帧生成部署选项补齐 6X；XeSS 下禁用并回退 6X，后端校验 `{1,2,3,5}` 并夹到 3；XeSS 不再写入 `[DLSSG]` 选项；超分 Off 文案走本地化。
- 修复“更新”被当成“还原”执行；部署选项写入 manifest 并在下次打开弹窗时预填。
- 帧生成选项措辞对齐上游：生成帧倍率、一致性档位、DLSS-G 预设 A/B/C 说明、光流分辨率、无 HUD 输入；后端校验全部合法值，拒绝 Auto/On/5X 等已移除或不支持的值。

## 2.3.8

- 版本号提升到 2.3.8，包含 2.3.7 的全部修复。
- 所有页面取消显卡门槛，任何显卡都可部署，只检测并展示型号与驱动版本。
- 修复“每次启动自动扫描游戏库”开关不生效。
- 修复手动添加游戏要选两次、连续弹两次文件选择框。
- 修复 C# 2.x 显卡伪装备份导致的 `gpuSpoof.inspect · Internal`、页面一直“正在加载游戏库缓存…”。
- 扫描与刷新错误分开提示；扫描期间防止重复点击；所有失败命令写入日志。

## 2.3.7

- 帧生成、Smooth Motion、DLSS5、ANR 全部取消显卡门槛：任何显卡、甚至未检测到显卡都可以部署，只保留显卡型号与驱动版本的检测和展示。
- Smooth Motion 组件包按路由回退：`Sm86`/`NotNeeded`/未知用 `rtx30`，`Sm75`/`Gtx16`/`Pascal` 用 `rtx20`；未检测到显卡时同样回退，不再拒绝。
- 扫描按钮在扫描期间重新进入加载态并屏蔽重复点击（恢复行为规格里的“同一时刻只允许一个扫描任务”）。
- “扫描失败”不再把扫描后的列表刷新错误算进去：扫描本身失败、刷新失败分别提示，并附带失败的命令名与错误码。
- 所有 FFI 命令失败都会写入 `logs/fgm.log` 的 `command failed`（command/code/reason），导出的诊断包可直接定位是哪个命令失败。
- 打开帧生成页刷新失败时也会提示具体命令，而不是静默失败。
- 修复关于页“每次启动软件时自动扫描游戏库”开关保存后不生效的问题：启动加载缓存和首屏后按设置执行一次完整扫描（静默成功提示）。
- 修复手动添加游戏要点两次、会连续弹两次文件选择框的问题：前端传给 `library.addManual` 的字段名改为后端要求的 `exePath`，后端同时兼容旧的 `path`。
- 修复 C# 2.x 升级用户带显卡伪装备份时 `gpuSpoof.inspect` 返回 `Internal`、帧生成页左侧一直“正在加载游戏库缓存…”并弹出“扫描失败：Internal”的问题：自动迁移 C# 的 `entries/enumKey/applied/original` 备份格式；无法解析的备份重命名为 `.json.bad`，不再阻断扫描与页面刷新。

## 2.3.6

- REFramework 内置资产更新到 `nightly-01441`（pack 1.1.0）。
- 已部署的 REFramework 可在资产更新提示里直接点击“升级”，原位替换为新资产并保留原始备份。
- 资产更新报告新增 `upgrades` 字段；存在待升级项时不写入已确认指纹，内置 pack 版本变化也会使指纹失效。
- 修复 Re Engine 检测只查目标目录、漏掉游戏安装根目录的问题。
- 帧生成代理槽与自动 REFramework 冲突时禁用 `dinput8.dll` 选项。
- 左下角进度条取消按钮恢复可点击。

## 2.3.5

- 完成 Electron + Rust 版本的部署、还原与内置资产清理审计。
- 兼容 C# 2.x 的部署清单与备份目录，升级后保留已部署记录。
- 安装器使用旧版 AppId，支持 C# 2.x 用户原地升级并清理旧 .NET 文件。
- 修复移除游戏后重新扫描又进入已移除列表的问题。
- 修复 SM 关闭后帧生成仍显示冲突的问题。
- 帧生成、Smooth Motion、ANR 三者互斥，后端与界面双重校验。
- ANR 卡片显示平台、图形 API、部署状态。
- 优化启动阶段封面加载与页面切换卡顿。
- 问题反馈支持日志上传、回复同步、未读红点和我的反馈。

## 2.3.4

### Fixed

- 修复没有 NVIDIA 驱动配置的游戏（如 Banana Airways Demo）开启 Smooth Motion 后显示“组件已部署”但驱动仍是“未知/未设置”、按钮不变成“关闭”的问题：按 DRS 要求用裸文件名 + `fileInFolder` 关联 EXE；开启、关闭和状态读取统一使用“直接查找失败后再枚举 application”的回退；写入后验证该 EXE 能解析到配置，验证失败会回滚组件。

## 2.3.3

### Added

- 记忆主窗口大小和最大化状态，下次启动恢复上次的窗口尺寸。

### Fixed

- 关于页内容超出窗口高度时可以完整滚动到底部，“反馈”卡片不再被裁切。
- 修复 Win10 多显卡/虚拟显示器环境下“硬件加速 GPU 计划”误显示为已关闭：改为枚举所有显示适配器读取实际状态；设置已开但尚未生效时显示“待重启生效”。
- 修复 DLSS5 卸载误删用户第三方 ReShade 系 mod（如雪月的 `dxgi.dll`）的问题：保留 ReShade 官方卸载器，但只在代理 DLL 与 bundled setup 内的 ReShade 模块 SHA-256 完全一致时运行；官方卸载器运行前暂存并恢复 `d3dcompiler_47.dll`，代理不匹配、被替换或无法验证时跳过并保留。

## 2.3.2

### Added

- 发行物随附第三方许可与声明（`licenses/`），关于页新增“第三方许可”入口。
- 游戏卡片“打开文件夹”改为文件夹图标按钮，并统一放在红色垃圾桶左侧；ANR 游戏卡片补上垃圾桶移除按钮。

### Changed

- 帧生成的 `alternatives\` 备用代理不再复制到游戏目录，只部署当前选中的代理；重新部署切换代理时先删除旧代理，再写入新代理，避免游戏目录同时存在两个代理。
- 硬件加速 GPU 计划改为读取 WDDM 2.7 实际状态（`D3DKMTQueryAdapterInfo` 的 `HwSchEnabled`），注册表 `HwSchMode` 只作为回退；注册表值缺失时不再显示“未知”。

### Fixed

- ANR 还原改为强制卸载语义：游戏运行时重写 `OptiScaler.ini` 不再导致还原卡在“需修复”；还原后仍处于 `Partial`/`Conflict` 时会明确提示未完全还原，而不是错误地提示成功。

## 2.3.1

### Added

- ANR full 包部署前增加代理入口选择：默认自动选择空闲槽，也可手动指定 `dxgi.dll` / `winmm.dll` / `version.dll`；被其他功能占用的入口会显示占用者并禁用。

### Fixed

- 修复帧生成清理完成后左下角全局进度卡不消失的问题：操作结束统一收起进度卡。
- 兼容 ANR FG V.B16：包结构、代理文件名和 addon 目录均未变化，现有下载/更新/备份/还原流程无需修改。

## 2.3.0

### Added

- 帧生成资产更新至上游 0.4.2：RTX 50（Blackwell）使用专用 `.bw` 内核镜像，Cyberpunk 2077 3440×1440 实测 4X 每真实帧 6.54 → 4.68 ms；4K MV splat 优化再快 3.0–5.6%；XeSS 3X/4X 支持抖动运动矢量；`[XeSSFG] UseHudless=Auto` 现在等同 `0`。
- XeSS 光流分辨率新增 `CoarseAt4K` 选项。
- 帧生成支持范围扩展到 RTX 20–50 系；RTX 40/50 走 PTX 内核。移除部署界面的显卡拦截，显卡检测仍用于展示型号和驱动。
- 顶部导航和页面标题由“帧生成”改为“DLSS-G 帧生成”，与 ANR 帧生成、DLSS5 / ReShade 区分。

### Fixed

- 0.4.2 代理 DLL、运行时、XeSS 内核和 INI 模板全部更新并重新校验哈希；0.4.1 部署可直接更新，沿用原备份。

## 2.2.0

### Added

- DLSS5 跟随上游更新至 GITC Uplift 2.0.0（pack 6.8.2）：支持游戏自带 DLSS 5、修复 DX12 帧生成闪烁与虚幻引擎 Before Framegen 失败。已部署用户会看到“需更新”，更新时保留原备份；GITC 2.0 起 NR 每次启动默认关闭，需在 ReShade 面板开启（或在 `ReShade.ini` 的 `[Uplift]` 设置 `StartEnabled=1`）。
- 新增 ANR 帧生成页面：在线下载 full 包，导入官方 full/addon 压缩包，按游戏自动选择代理或写入 OptiScaler addon 并支持还原，支持显卡检测、封面、添加游戏与已移除的游戏，网盘下载入口预留。
- ANR 页面打开时自动检查上游最新版本；有新版本时提示更新，先下载新包，再原地更新已部署游戏（保留原始备份），无需先卸载。
- ANR 在线下载实时显示进度条、百分比和下载速度（KB/s 或 MB/s）。
- ANR 游戏卡片新增【启动游戏】按钮。
- ANR 游戏卡片移除“进游戏后打开 DLSS Frame Generation”的常驻提示；缺少组件、代理冲突等原因仍按需显示。
- 帧生成页的“资产文件夹”改为指向可写数据目录，下载/导入的组件（含 ANR）会出现在该目录。
- 部署前对全部资产做分块 SHA-256 预检，30 秒无进展超时；校验失败不备份、不写游戏目录，并在进度中显示“校验文件”。
- 部署会话写入 `state/sessions` 心跳；下次启动可识别中断或卡住的部署。
- 部署、还原、清理前检查游戏进程，运行中直接提示先关闭游戏。
- ReShade 快捷键在游戏运行或 `ReShade.ini` 被锁时进入持久化队列，后台重试，游戏退出后自动补写。
- DLSS5 安装前检查重复 ReShade 代理入口和入口位数；GITC 的 32 位游戏支持保留。
- 帧生成 / Smooth Motion / ANR 三个页面的游戏卡片增加跨模式部署徽章，部署任一模式后其他页面同步显示。
- AMD / Intel 机器在缺少 `nvidia-smi` 时回退读取注册表显示显卡名称和驱动版本。

### Fixed

- 修复 Smooth Motion 反作弊提示上方多出一行空白。
- 修复热键队列在 DLSS5 已卸载后重建 `ReShade.ini` 的问题。
- 修复并发写入 `ReShade.ini` 可能互相覆盖的问题。
- 帧生成页“资产文件夹”同时显示内置资产与下载/导入资产，不再只剩 ANR。
- ANR 网盘入口拆分为【百度网盘下载】【夸克网盘下载】。
- 去除资产清理结果弹窗中多余的两条分隔线。
- 日志页新增【清理日志】：删除历史 `*.log`，保留当前正在写入的日志文件。
- 各模式页左侧卡片新增支持显卡与 GitHub 资产来源入口（含 GitHub 图标，点击用系统浏览器打开原仓库）。
- ANR 组件与游戏卡片的状态改为醒目徽章：未下载 / 已就绪 / 有更新 / 已部署 / 未部署 / 需修复。
- ANR 下载在 GitHub API 额度耗尽时自动改用 release 重定向 + `SHA256SUMS.txt` 校验，不再因 API 限流无法下载；支持可选的 `GITHUB_TOKEN` / `GH_TOKEN`。
- 修复 ANR 还原后仍显示【还原】的问题：清理 ANR/OptiScaler 运行时产生的日志和 Vulkan loader，再完成还原状态。
- 修复英文界面顶栏 About 与语言切换重叠/溢出，英文导航改用短标签，语言切换始终可见。
- 修复 ANR 页面“实验性”徽章与标题垂直不对齐。
- 修复窗口只能上下拉伸的问题：WebView2 不再覆盖左右边框，窗口可横向调整大小。
- 修复 ANR 部署/还原后其他页面徽章不刷新：ANR 写操作现在会使 `games.state` 缓存失效并广播库变更，页面重新显示时也会刷新。
- 修复部署进行中切换页面可能缓存半完成状态的问题：写操作结束后再次清理状态缓存。
- 帧生成与 Smooth Motion 的部署入口增加后端显卡门控，AMD/Intel 或不受支持的显卡无法绕过前端直接调用部署。

## 2.1.9

### Added

- 已移除的游戏支持【删除记录】：只从游戏库删除该条目，不删除游戏文件和部署备份；游戏目录不存在时标记“游戏目录不存在”并禁用恢复。

### Fixed

- WebView2 禁用本地 WebAssets 的 HTTP 缓存，升级后不会继续加载上一版本的界面、脚本和样式。

## 2.1.8

### Fixed

- 修复安装完成后无法自动启动新版本的问题：安装程序通过 ShellExecute 启动主程序，由 UAC 正常提权，不再报“错误代码 740：请求的操作需要提升”。
- 卸载清理同样改为通过 ShellExecute 提权，避免卸载时出现 740 错误。

## 2.1.7

### Added

- 帧生成和 Smooth Motion 游戏卡片新增【启动游戏】按钮：Steam 走 `steam://rungameid`，Epic 走 `com.epicgames.launcher://`，手动/散装游戏直接运行所选 EXE；Xbox 游戏保持禁用。
- 主程序改为启动时请求管理员权限，可直接写入 `C:\Program Files` 等受保护目录，解决默认安装在 C 盘的游戏无法部署的问题。Xbox/商店游戏的 `WindowsApps` 仍按只读处理。

### Fixed

- DLSS5 安装或卸载后，帧生成卡片会立即刷新代理占用状态，不再残留 `dxgi.dll · DLSS5` 徽章。
- 更新安装包在运行前重新校验文件名、大小和 SHA-256，避免提权后执行被替换的安装包。

## 2.1.6

### Added

- 更新检查改为可镜像的 `update.json`：GitHub raw、`ghfast.top`、`gh-proxy.com`、`ghproxy.net` 回退；安装包下载强制校验大小和 SHA-256，失败自动换线。
- 更新弹窗新增【夸克网盘】和【百度网盘】按钮；关于页的“网盘下载”同步改名为“夸克网盘”。
- DLSS5 增加代理入口选择：默认项标“（自动）”，DX9 用 `d3d9.dll`、DX10/11/12 用 `dxgi.dll`；可手动覆盖但会检查与游戏 API 的兼容性。
- DLSS5 增加 ReShade 呼出键选择，默认 Home，写入 `ReShade.ini` 的 `[INPUT] KeyOverlay`。
- 新增 RE Engine 检测（`re_chunk_000.pak` 等标记）和 REFramework 可选组件；卡普空 RE Engine 游戏默认勾选，MT Framework 游戏不误装。REFramework 同时服务帧生成和 DLSS5。
- 部署 REFramework 前先检测已有安装：已装过 REFramework（含自更新版本）自动跳过并弹窗说明；其他 Mod 的 `dinput8.dll` 不再误判为 REFramework，会提示入口已被其他 Mod 占用并跳过自动安装。
- 帧生成游戏卡片直接标出代理占用：`dxgi.dll · DLSS5`、`dinput8.dll · Reframework` 等徽章与 Steam/Epic、API、部署状态排在同一行；DLSS5 与帧生成部署弹窗也会说明代理被哪个组件占用，占用项不可选。

### Fixed

- 还原时单个文件被游戏/杀毒软件占用或拒绝访问，不再中断整个还原；该文件会列入冲突或残留，其他文件继续处理。
- 只有警告或残留、没有实际冲突文件时，不再显示“强制还原”提示；强制还原入口只在存在冲突文件时出现。
- 强制还原可处理“原备份丢失”的文件，不再让部署记录永远停在 Partial。
- 还原日志记录具体的冲突文件、残留文件和警告内容，不再只有数量。

## 2.1.4 (unreleased)

### Fixed

- 还原时单个文件被游戏/杀毒软件占用或拒绝访问，不再中断整个还原；该文件会列入冲突或残留，其他文件继续处理。
- 只有警告或残留、没有实际冲突文件时，不再显示“强制还原”提示；强制还原入口只在存在冲突文件时出现。
- 强制还原可处理“原备份丢失”的文件，不再让部署记录永远停在 Partial。
- 还原日志记录具体的冲突文件、残留文件和警告内容，不再只有数量。

## 2.1.3 (unreleased)

### Fixed

- 帧生成还原失败时列出具体冲突文件，并提供“强制还原”：确认后删除这些文件，或恢复部署前的原文件，不需要用户手动去游戏目录删除。
- 冲突不再一律说成“用户修改”：ReShade、游戏、插件或另一个 Mod 在运行时改写文件也会造成哈希不一致。
- 加固 Win10 上安装后启动/关闭时的 `Cannot access a disposed object`：WebView2 事件解绑、窗口关闭后的 UI 回调、后台任务取消和信号量释放都处理已释放对象。

## 2.1.2 (unreleased)

### Fixed

- Smooth Motion 开启/关闭失败时不再只显示 `enable failed`：错误按错误码本地化，日志记录游戏、目录、错误码、诊断和上下文。
- Smooth Motion 不再硬拦截反作弊游戏：仍显示红色“反作弊”徽章和风险提示，但允许用户自行决定是否开启。
- 反作弊检测避免把 `BepInEx.dll` 误判为 BattlEye。
- DLSS5 旧版文件检测会列出具体文件名，并识别第三方 `renodx-dlss-*` 整合包；仅检测到旧版文件时按钮显示“清理旧版文件”，不再让人误以为本软件部署过 ReShade。

## 2.1.1

### Fixed

- Witcher 3 等只导入 `dxgi.dll` 的游戏，使用 `x64_dx12` 目录名补判 DX12。
- 扫描结果 API 为 Unknown 时，DLSS5 安装使用详情页选中的 API，不再强制自动检测失败。
- 扫描不到渲染 EXE 的游戏，在详情页手动选择 EXE 后可以安装 DLSS5，不再因为 `available=false` 永久锁死。

## 2.1.0

### Added

- 新增 Xbox/Microsoft Store 游戏扫描：识别 `XboxGames` 下的 `Content`/`MicrosoftGame.config`/`AppxManifest.xml`，并支持可移动磁盘；受保护目录只读展示，不绕过 ACL。

### Changed

- DLSS5 pack 更新到 `6.8.1`，内置 GITC Uplift `1.8.0`：更新 `gitc-uplift.addon64`、`addon32`、`gitc-uplift-helper64.exe` 和 `Uplift.fx`；模型与 ReShade 6.8.0 不变。
- 移除内置 WebView2 运行时，应用使用系统安装的 WebView2。
- 保留 .NET 10 CET 关闭和启动失败日志。
- 安装器使用 Inno Setup 6.7.4 + 64 位 Setup Loader。

## 2.0.10 (unreleased)

### Fixed

- 关闭 .NET 10 apphost 的 CET 兼容位。未完全更新的 Windows 10 22H2（KERNELBASE 19041.1949）会因 CET 检查在 CoreCLR 启动阶段以 `0x80131506` 崩溃，应用无日志、无窗口。
- 日志收集器支持自定义安装目录（读取 Inno 的 InstallLocation/App Path/DisplayIcon/UninstallString），并收集 WER `Report.wer`、CPU 和 KERNELBASE 版本。

## 2.0.9 (unreleased)

### Changed

- 应用目录内置固定版 WebView2 x64 运行时，优先使用它启动，不再依赖用户系统里的 Edge WebView2。
- 新增 `collect-fgm-logs.cmd`，即使主程序打不开也能把系统、WebView2、安装文件和日志收集到桌面 zip。
- 启动失败时写入 `startup-failure.log` 并显示日志路径；单实例冲突不再静默退出。

## 2.0.8 (unreleased)

### Changed

- 安装包改用 Inno Setup 6.7.4，并启用 64 位 Setup Loader，避免部分 Windows 10 22H2 用户双击安装包无响应或出现 “Unknown Hard Error”。

## 2.0.7 (unreleased)

### Changed

- 非 Vulkan 的 DLSS5 / ReShade 恢复默认离线解包安装，避免官方 setup 每次 60–100 秒的联网等待；离线失败时才自动回退官方 setup，Vulkan 仍然只能使用官方 setup。
- 界面不提供手动选择官方安装器的入口。

### Fixed

- DLSS5 自动模式对 DX10/11/12 改用 `dxgi.dll`，与旧项目一致；此前自动检测 DX12 时误写 `d3d12.dll`，可能导致部分游戏（如永劫无间）无法启动。显式选择 API 时仍使用该 API 自己的代理。
- 彻底卸载会清理所有检测到的 ReShade 代理模块，而不只清理一个。

## 2.0.6 (unreleased)

### Changed

- DLSS5 / ReShade 恢复使用官方 ReShade setup 安装；官方安装失败时才回退到内置 DLL 解包（Vulkan 只能走官方安装器）。

### Fixed

- 彻底卸载会按 pack 文件表清理 `reshade-shaders` 下遗留的 shader 与纹理；仍有残留时如实报告，不再提前丢弃部署清单。
- 卸载后不再因为残留文件停留在“已部署（无记录）”并锁死安装按钮；该状态下允许重新部署。
- 安装或卸载结束后关闭全局进度提示，不再残留“正在安装 ReShade”。

## 2.0.5 (unreleased)

### Fixed

- Steam 校验或手动恢复把游戏文件还原成原版后，还原流程不再误判为“文件冲突”，会正常完成还原。

## 2.0.4 (unreleased)

### Fixed

- 还原帧生成时若文件被游戏或用户修改，明确提示“还原未完成”和冲突数量，不再误报还原成功。

## 2.0.3 (unreleased)

### Fixed

- 修复部署目标下拉框滚动条无法拖动、点击后菜单关闭的问题。

## 2.0.2 (unreleased)

### Fixed

- 显卡型号伪装卡片中的驱动记录名称过长时溢出徽章，现在会自动换行并保持在卡片内。
- 还原帧生成时若游戏进程未完全退出，显示本地化的失败原因而不是英文诊断文本。
- 修正 `Program Files\Steam\steamapps\common\...` 等游戏目录被误判为受保护系统目录的问题。
- 帧生成部署被 Smooth Motion 锁定时，卡片上直接显示红色原因提示。

### Changed

- 安装器改为 Inno Setup，安装向导允许用户选择安装目录。
- 更新下载完成后静默安装到当前目录并重新启动程序。
- 安装器会清理 2.0.1 Velopack 安装目录、快捷方式和注册项，但保留本地游戏库、配置和备份数据。
- 安装/卸载界面跟随 Windows 显示语言；中文系统显示中文，其他语言显示英文。
- 升级时先按旧安装清单清空旧目录，再写入新版本，避免旧文件残留。
- 安装包文件名带版本号，发布目录只保留最新安装包。

## 2.0.1 (unreleased)

### Fixed

- 扫描游戏库时正确释放 DRS 会话并调用 `NvAPI_Unload`，修复连续扫描内存持续增长。
- Smooth Motion 页面恢复 NVAPI 状态读取，不再显示接口导出错误。
- 帧生成与 Smooth Motion 列表重渲染时保留滚动位置，部署后不再跳回顶部。
- 帧生成/SM 页滚动条改为滚动时显示、停止后淡出。
- 语言默认跟随 Windows 显示语言，旧设置迁移到 `system`。
- 诊断包导出改为系统“另存为”对话框，取消或完成后清理临时文件。
- 安装版更新下载完成后自动退出并启动版本化安装包。
- 显卡型号伪装确认框改为应用内模态框：目标型号徽章展示，关键警告红色显示。

## 2.0.0 (unreleased)

### Added

- 从零搭建 .NET 10 / WPF / Wpf.Ui 单进程架构。
- 五层项目结构：Domain / Core / Infrastructure / App / Cli。
- 中央 NuGet 版本管理、Nullable、分析器、warnings-as-errors。
- Serilog 文件日志、`AppPaths` 数据目录、DI 组合根。
- xUnit v3 + Microsoft.Testing.Platform 测试基础设施。
- CLI `--version` / `--paths`。
- CI 与本地质量门禁：格式、构建、测试、文件行数、分层、硬编码路径、Core 本地化字符串检查。
- 架构文档、行为规格模板、ADR 和路线图。

### Phase 1

- 领域错误模型：`ErrorCode`、`AppError`、`Result<T>`。
- 路径安全：`SafePath`，覆盖绝对路径、`..`、UNC、ADS、保留设备名、系统目录。
- INI 解析/编辑/stock 覆盖：保留注释和未知行，大小写不敏感。
- 资产包协议：`pack.json` schema、严格 JSON 读取、payload 大小/SHA-256/INI 模板/安装器校验。
- 四个真实 pack：FrameGen、Smooth Motion RTX30、Smooth Motion RTX20、DLSS5/ReShade。
- CLI：`pack validate <dir> [--no-hash] [--schema-only]`。
- 便携版发布流程：自包含 win-x64、`portable.flag`、`data\` 数据目录、纯文件夹输出。
- 行为规格：路径安全、INI、资产包。
- 112 个单元/集成测试。

### Phase 2

- GPU 读取：nvidia-smi 名称/驱动、HAGS 注册表、旧版路由表与 R580 / 616.64 闸门。
- 游戏库：Steam（多库 VDF/appmanifest）、Epic 清单、WeGame 尽力扫描、固定盘散装目录、手动 EXE。
- 渲染 EXE：旧版权重评分与排除表；无信号时返回未识别。
- 图形 API：PE 导入 + 文件名 token + DXVK wrapper + Vulkan/DX12 sibling + Unity/Unreal/CryEngine 回退。
- `library.json` 缓存、忽略列表、手动条目、损坏隔离。
- WPF 外壳与四页：游戏库、GPU 状态、日志与诊断、关于。
- CLI：`gpu`、`library list/scan [--json]`、`logs tail [--lines N]`。
- 行为规格：`library.md`、`gpu.md`。
- 真机验收：7 个游戏，API 与旧版一致；GPU RTX 3070 / SM86。

### Phase 3

- 统一部署引擎：部署计划、跨进程文件锁、原件备份、原子写入、哈希校验、manifest 状态机。
- 备份存储：按目标路径哈希分目录，支持重复部署复用原始备份。
- 安全还原：只删除仍匹配部署哈希的文件；用户修改保留并报告冲突；恢复原始备份。
- 状态检测：未部署 / 已部署 / 需更新 / 不完整 / 文件冲突 / 已安装无记录。
- FrameGen 选项与 INI：代理槽、优化档、帧数、Preset、引擎、SR 模式、XeSS flow/HUD-less。
- CLI：`deploy inspect|framegen|restore`。
- 游戏库 UI：部署状态列、部署/还原按钮、进度与确认。
- 便携版内置 FrameGen 资产包。
- 行为规格：`deployment.md`；测试增至 196 个。

### Phase 4（Smooth Motion）

- NVAPI DRS 适配器：动态加载 `nvapi64.dll`，查找/创建 profile，读写设置 `0xB0D384C0`，保存并用新会话读回复核。
- Smooth Motion 组件部署/还原：RTX 30 单文件、RTX 20 三件套，接入统一部署引擎。
- Smooth Motion 页面与 CLI：`inspect` / `enable` / `disable` / `restore`。
- FrameGen 完整选项 UI/CLI：代理槽、优化档、帧数、Preset、引擎、SR、XeSS flow/HUD-less。
- 真机验证：RTX 3070 + 621.01，开启读回 1、关闭读回 0、还原后组件移除。
- 测试增至 197 个；`smooth-motion.md` 行为规格。

### Phase 4（DLSS5 核心）

- 图形 API 探测接入 DLSS5：DX9/10/11/12、Vulkan、OpenGL 映射到 ReShade 参数。
- ReShade 安装器：哈希校验、`--headless --api <api>`、240 秒超时、stdout/stderr 捕获、失败回滚。
- 114 个 pack 文件部署：addon/helper/model/shaders/effects；`ReShade.ini` 搜索路径写入。
- 状态检查与还原；ReShade 模块/INI 保留并提示。
- CLI：`dlss5 inspect|install|restore`。
- 真机验证：VTube Studio 临时副本，ReShade 安装成功、114 个文件部署、还原无冲突。
- DLSS5 页面：逐游戏安装/还原，带 GPU 路由闸门；便携版改为纯文件夹输出。

### Phase 4（DLSS5 卸载）

- 检测 ReShade 模块（文件版本信息）与旧版 RenoDX 残留；检测到旧版时阻止安装并返回 `LegacyInstallPresent`。
- `dlss5 uninstall`：部署引擎还原、官方 ReShade 卸载器（`--state uninstall`）、直接删除回退。
- 清理 GITC 组件、已知 shader、旧版 addon/model、插件运行时残渣、Agility SDK `D3D12Core.dll`。
- 删除前需用户在 UI 二次确认；返回已删除与仍被占用的文件列表。
- DLSS5 页面增加卸载按钮；夹具验证剩余 0。

### Phase 5（系统集成）

- 显卡名称伪装：固定型号白名单、`DeviceDesc` 单值修改、备份与读回校验、驱动名/原始值两种还原。
- 独立提权助手 `fgm-next-elevated.exe`：只接受 `--gpu-apply` / `--gpu-restore` 白名单参数，结果写临时 JSON。
- GPU 页面伪装卡片：型号选择、风险提示、UAC 提权、状态刷新。
- 设置页：启动自动扫描、Steam 封面开关、数据目录入口、HAGS 系统设置快捷入口。
- 设置持久化到 `config/app.json`，损坏文件隔离为 `.bad`。
- Steam 封面：本地 grid/librarycache 优先，缺失时从 Steam CDN 下载到 `cache/covers`。
- 修复窗口启动时使用 Mica 背景导致内容不绘制的问题，改用不透明背景。
- 中英文运行时切换：导航、页面、按钮、状态与确认框文案；语言设置持久化到 `config/app.json`。
- 界面固定浅色（不做深色适配）；游戏库封面占位、英文列宽和页脚换行。
- 布局按旧版重构：GPU 状态与显卡伪装并入“帧生成”左侧栏，移除独立 GPU 导航；部署参数改为点击游戏“部署”后弹出的确认面板。
- 浅色 Apple 风格调色板与字体：系统蓝强调色、圆角卡片、页面淡入/位移和弹出面板缩放动效。
- 游戏列表改为卡片行，操作按钮固定间距，避免表头挤压和按钮重叠；字号与对比度整体上调。
- WebView2 全 UI：本地 HTML/CSS/JS + 模块化 C# 消息桥；帧生成、Smooth Motion、DLSS5、日志、设置、关于全部迁移；删除旧 WPF 页面/ViewModel/主题服务。
- 顶部横向导航替代左侧栏并右对齐，压缩窗口标题栏；扫描按钮改为绿色；EPIC/无 Steam 封面的游戏使用 EXE 图标兜底。
- 收窄 GPU 侧栏、放大游戏卡片与路径显示；增加导航滑动指示、扫描 loading、封面淡入、进度流光和 reduced-motion。
- 页面切换、导航指示器、卡片悬停/错峰入场、弹层模糊与缩放动效。

### Notes

- 不读取或迁移旧版数据。
- 旧仓库和旧版更新源保持不变。
- 安装包（Velopack）暂缓；先交付便携版验收。
- 真实游戏逐项对照和 UI 视觉打磨仍在进行。
