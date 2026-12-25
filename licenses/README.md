# 第三方许可与声明（Third-party licenses and notices）

本目录随安装包与便携版一起发布到程序的 `licenses\` 子目录，列出本程序分发的每一个第三方组件的来源、
版权归属与许可全文。界面上可在「关于」页点「打开许可目录」直接打开本目录。

本程序自身以 MIT 许可发布，全文见 `FrameGenManagerNext-LICENSE.txt`。

## 组件一览

| 组件 | 当前内置版本 | 随哪个资产包分发 | 许可 | 全文 |
| --- | --- | --- | --- | --- |
| FrameGen Manager-Next | 见「关于」页 | 程序本体 | MIT，Copyright (c) 2026 XiaoQAQ10086 | `FrameGenManagerNext-LICENSE.txt` |
| dlssg for sm86（sdli1995） | 0.4.3-bugfix2（运行时 310.9.16，支持在线增量更新） | `framegen.sm86`（`version.dll`、`dlssg_sm86.ini`、`dlssg_sm86\`；`alternatives\` 只随 pack 分发，按上游说明不部署到游戏目录） | MIT，Copyright (c) 2026 sdli1995；另含 Intel XeSS SDK、NVIDIA DLSS 等第三方条款 | `dlssg_for_sm86\LICENSE.md`、`dlssg_for_sm86\THIRD_PARTY_NOTICES.txt` |
| Frayxel Frame Generation（shiquc） | 0.8.3（含精简版 OptiScaler FXFG 注入组件） | `frayxel.optiscaler`（`OptiScaler.dll`、`OptiScaler\frayxel_*.dll`、`OptiScaler.ini`） | MIT，Copyright (c) 2026 shiquc；OptiScaler 为 MIT，Copyright (c) 2024 cdozdil | `frayxel\Frayxel_LICENSE.txt`、`frayxel\OptiScaler_LICENSE.txt` |
| Smooth Motion（RTXMFG）与 Ultimate ASI Loader（ThirteenAG） | 3.0.0-fix40（RTX 20 / 30 统一版） | `smooth-motion.rtx30` / `smooth-motion.rtx20`（`version.dll` / `winmm.dll` / `dinput8.dll`、`RTXMFG\RTXMFG.asi`、`RTXMFG\RTXMFG.ini`） | MIT（RTXMFG，Copyright (c) 2026 Pipo；Ultimate ASI Loader，Copyright (c) 2023 ThirteenAG）；详见 `smooth_motion\PROVENANCE.txt` | `smooth_motion\LICENSE.txt`、`smooth_motion\PROVENANCE.txt`、`smooth-motion\UAL_LICENSE.txt` |
| ReShade（Add-on 版） | 6.9.1（支持在线增量更新） | `dlss5.reshade-gitc`（官方安装器 `ReShade_Setup_6.9.1_Addon.exe`，校验哈希记录在 pack 里） | BSD 3-Clause，Copyright 2014 Patrick Mours | `reshade\LICENSE.md` |
| GITC-Uplift | 2.1.0（支持在线增量更新） | `dlss5.reshade-gitc`（`gitc-uplift.addon64/32`、`gitc-uplift-helper64.exe`、`nvngx_dlssnr.dll`、`Uplift.fx`） | MIT，Copyright (c) 2026 Hussain Abdullah；其 notices 另含 ReShade add-on 头文件（BSD-3-Clause）、ImGui、minhook | `gitc_uplift\LICENSE.txt`、`gitc_uplift\THIRD_PARTY_NOTICES.md` |
| ReShade effects（reshade-shaders 分发包） | — | `dlss5.reshade-gitc`（写进游戏的 `reshade-shaders\Shaders\`、`Textures\`） | 逐文件版权头：多数 MIT；iMMERSE 为 Pascal Gilcher「All rights reserved」；FXAA 为 NVIDIA FXAA 3.11 | `reshade_shaders\README.md` |
| REFramework（praydog） | nightly-01481（pack `1.4.1481`，支持每夜版 / 官方正式版双通道在线更新） | `reframework`（`dinput8.dll`、`reframework_revision.txt`） | MIT，Copyright (c) 2019 praydog | `reframework\LICENSE.txt` |
| ANR 帧生成（基于 OptiScaler） | 运行时获取 | **不随包分发**：安装时由程序按上游清单下载，或用户自行准备 | 见上游项目 | — |
| Electron / Chromium 与 Rust 依赖 | 见 `package-lock.json` / `Cargo.lock` | 程序本体与原生插件 `fgm_node.node` | Electron（MIT）、Chromium（BSD-style）、Rust 依赖（主要为 MIT / Apache-2.0） | 见程序目录 `LICENSE.electron.txt` / `LICENSES.chromium.html` |
| Simple Icons（Bilibili / Douyin 图标） | 最新 | 程序 UI（`renderer/icons/*.svg`） | CC0 1.0；Bilibili / Douyin 商标归各自所有者 | `icons\README.md` |

## 分发方式

- 资产包只携带运行所需的文件；上表列出的许可与声明文本作为 `licenses\` 目录与程序一起发布，
  不塞进每个游戏目录，避免污染游戏安装。
- 每个资产包的完整文件清单与哈希在 `packs\<packId>\pack.json`；校验命令：
  `fgm-next pack validate assets\packs\<packId>`。
- 上游资产发布新版本导致文件变化时，`licenses\` 里的对应文本会同步更新。

## 已知说明与历史兼容

- **iMMERSE**（Pascal Gilcher）：文件头写明未经许可不得以任何介质复制，但这些文件来自作者本人在
  ReShade 官方 shader 仓库的公开发布，本程序未修改、原样分发。若要求彻底规避该条款，需要从
  `dlss5.reshade-gitc` 的打包内容中剔除 `iMMERSE` 目录（相关效果将不可用）。详见
  `reshade_shaders\README.md`。
- **Smooth Motion（已退役的 FluxMotion 兼容）**：旧版曾短暂内置的实验性 FluxMotion 组件已彻底退役并移除，
  当前统一采用上游原版 Smooth Motion（`3.0.0-fix40`）；老用户升级时程序仍保留对历史 FluxMotion 文件与
  DRS 配置的安全无冲突清理能力。
