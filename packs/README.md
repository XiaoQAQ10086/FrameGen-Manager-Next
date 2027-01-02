# packs

本目录存放**资产包清单**（`pack.json`），由 `build/generate-packs.ps1` 生成。payload 二进制不进入 git，生成在 `assets/packs/<pack-id>/`。

第三方许可文本不进 pack：统一放在仓库根目录的 `licenses/`，发布时随安装包与便携版落到程序的 `licenses\`（见 `licenses/README.md`）。

当前资产包：

| Pack ID | 版本 | 内容 | GPU 路由 |
|---|---|---|---|
| `framegen.sm86` | 0.4.3-bugfix2 | 六个代理 DLL（只把选中的那个部署到游戏根目录，其余五个留在 `alternatives/`）、`dlssg_sm86` 运行时、stock INI | Sm86 / Sm75 |
| `smooth-motion.rtx30` | 3.0.0-fix40 | SmoothMotion 3.0.0 Fix 40 统一版（`rtx30/version.dll`） | Sm86 |
| `smooth-motion.rtx20` | 3.0.0-fix40 | SmoothMotion 3.0.0 Fix 40 统一版（`rtx20/version.dll`） | Sm75 |
| `frayxel.optiscaler` | 0.9.2 | Frayxel 0.9.2 双向光流核心（标准/平衡/性能三档，Ranked Flow v6 分档光流、栏杆校正、三后端 HDR 边缘保护与按需合成）+ 精简 OptiScaler 注入（DX11/DX12/Vulkan，上采样默认关闭） | Sm86 / Sm75 / Gtx16 / Pascal / NotNeeded |
| `dlss5.reshade-gitc` | 7.60901.20100 | ReShade 6.9.1 安装器、GITC Uplift 2.1.0 addon/helper、shaders、effects | Sm86 / Sm75 |
| `reframework` | 1.4.1482 | REFramework nightly-01482 的 `dinput8.dll` 与 revision 记录 | Any |

## 生成

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File build\generate-packs.ps1
```

默认从旧项目只读读取：

- `D:\AI Work\FrameGen Manager\dlssg-manager\apps\electron\bundled-assets`
- `D:\AI Work\FrameGen Manager\dlssg-manager\bundled-sm`
- `D:\AI Work\FrameGen Manager\dlssg-manager\apps\electron\bundled-dlss5`

生成后：

- 清单：`packs/<pack-id>/pack.json`（提交到 git）
- payload：`assets/packs/<pack-id>/`（git-ignored）
- 每个 pack 目录里都有一份 `pack.json` 副本，供 CLI 校验

## 校验

```powershell
fgm-next pack validate assets\packs\framegen.sm86
fgm-next pack validate packs\framegen.sm86 --schema-only
```

## 规则

- 不要手工改 `pack.json`；改生成脚本里的映射，然后重新生成。
- 资产文件变化必须重新生成，哈希会更新。
- `runInstaller` 只允许 `trust: bundled`；当前只有 DLSS5 的 ReShade 安装器使用。
- 版本是 **pack 版本**，不是程序版本；程序版本通过 `minAppVersion` 约束。
