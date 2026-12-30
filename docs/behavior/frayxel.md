# Frayxel (OptiScaler FXFG) 行为规格

## 定位与适用范围

- **底层方案**：基于 `shiquc/Frayxel-Frame-Generation` 的精简版魔改 `OptiScaler.dll` + Frayxel 三后端双向光流运行时（`frayxel_d3d12.dll`、`frayxel_gpu.dll`、`frayxel_vk.dll`）与 `D3D12Core.dll`。
- **硬件与游戏支持**：不限显卡品牌（NVIDIA / AMD / Intel 均可），不依赖游戏原生 DLSS / FSR / XeSS 或运动矢量，支持 DX11 / DX12 / Vulkan、SDR / HDR 与 `2×～6×` 补帧；仅限 64 位（x64）游戏。
- **资产分发策略**：标准内置包 `frayxel.optiscaler`（约 34 MB），仅随软件安装包内置、不做在线增量拉取；上采样默认关闭，仅开启 `FGOutput=FXFG`。

## 配置与部署

- 支持在部署弹窗与已部署后的「配置」弹窗中修改：
  - **代理 DLL 入口**（部署时）：`dxgi.dll` / `version.dll` / `winmm.dll` / `dbghelp.dll` / `d3d12.dll`，默认自动推荐首个未被占用的槽位并标示 `（自动）`。
  - **合成档位**：`standard`（标准版，全分辨率光流）/ `balanced`（平衡版，全分辨率光流 + 降低 SDR 亮度带宽）/ `performance`（性能版，半分辨率光流）。
  - **补帧倍数**：`2`～`6`（写入 `[FXFG] Multiplier`）。
  - **OptiScaler 菜单快捷键**：默认 `0x2D`（`Insert`），支持按键录制并写入 `[Menu] ShortcutKey`。
- 已部署游戏点「配置」时直接无损更新游戏目录内的 `OptiScaler.ini` 并同步更新备份清单的哈希与选项，无需卸载重装。

## 互斥与安全卸载无残留

- **互斥规则**：与 `framegen.sm86`、`smooth-motion`、`anr` 双向互斥；允许与 `dlss5`（ReShade）共存（代理 DLL 自动避让）。
- **无残留还原**：
  - 所有二进制 DLL（代理 DLL、`OptiScaler/frayxel_*.dll`、`OptiScaler/D3D12_OptiScaler/D3D12Core.dll`）严格走 SHA-256 校验，用户替换过的文件报冲突保留。
  - 若部署前目录原本存在用户的 `OptiScaler.ini` 或同名代理 DLL，还原时完整恢复备份；若 `OptiScaler.ini` 为本工具新建，即使游戏内按 `Insert` 修改过也在无其他冲突时一并删除。
  - 无冲突时自动清理 `OptiScaler.log` 及空的 `OptiScaler/` 目录。
- **全局集成**：已接入「一键还原」（`batchRestore`）与启动资产对账（`assets.reconcile`）。
- **核心版本跟进（2026-12-25，`0.8.1 → 0.8.3` + 新版 OptiScaler）**：更新内置 `OptiScaler.dll`、`OptiScaler.ini` 与三后端 Frayxel 运行时至上游 `v2026.12.25`（Frayxel `v0.8.3`），正式新增 `balanced`（平衡版）合成档位并优化整体性能。旧版 `0.7.5` / `0.8.1` 用户升级启动后由 `assets.reconcile` 自动执行无冲突安全清理并引导重新部署新版 `0.8.3`（即使游戏内按 `Insert` 改过新建的 `OptiScaler.ini` 也不会阻塞清理）。
- **核心版本跟进（2026-12-30，`0.8.3 → 0.9.0` + 12 月 28 日版 OptiScaler）**：更新内置 `OptiScaler.dll`（`20261228` 编译版）与三后端 Frayxel 运行时至上游 `v2026.12.26`（12 月 28 日重传版，Frayxel `v0.9.0`），带来三后端光流缓存与按需合成、SDR 固定 HUD 轮廓保护增强、多倍帧生成波动改善、RTSS 兼容性改善与部分输入延迟优化。旧版 `0.7.5` / `0.8.1` / `0.8.3` 用户升级启动后由 `assets.reconcile` 自动执行无冲突安全清理（含 `OptiScaler.log` 与 `OptiScaler/` 运行目录，容忍游戏内改写过的自建 `OptiScaler.ini`）并引导重新部署新版 `0.9.0`。
