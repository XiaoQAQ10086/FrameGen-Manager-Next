# 便携版与安装包（Rust + Electron）

脚本：

- `build/publish-electron.ps1`：构建 napi 插件、Electron 应用、便携目录/zip 与安装包。
- `build/installer-electron.iss`：Inno Setup 安装脚本。
- `ui-electron/scripts/package.js`：Electron 打包裁剪与 rcedit 品牌信息。

## 便携版

- 输出：`artifacts/portable-electron/FrameGen-Manager-Next/` 和同名 zip。
- 内容：`FrameGen-Manager-Next.exe`、Electron 运行时（裁剪 locale）、`resources/app.asar`（`native/*.node` unpack）、`packs/`（清单 + `assets/packs/` 载荷）、`licenses/`。
- 数据目录：exe 同目录 `userdata/`；`packs/` 位于 exe 同目录。
- 重新打包时保留便携目录里的 `userdata/`（构建前临时移出、构建后放回），但 zip 不包含 `userdata`，避免测试库被分发。
- `packs/` 先复制仓库清单，再把 `assets/packs/` 的载荷叠加进去；载荷不进 git，但发布包必须包含，否则部署会报 `FileNotFound`。
- 打包时会删除除 `en-US.pak`、`zh-CN.pak` 外的 locale，移除 `resources/default_app.asar`。

## 安装包

- Inno Setup 6.7.4，`UseSetupLdr=x64`，避免旧 32 位 loader 在 Win10 22H2 上无响应；`Compression=lzma2/ultra64`。
- 每用户安装：默认 `{localappdata}\Programs\{AppName}`；“选择安装位置”页始终显示（升级时也不隐藏），用户可以改到其他磁盘；安装前会检查目标目录可创建、可写。
- 安装前预检（`PrepareToInstall`）：
  - 递归清除 `{app}` 内旧文件的只读属性（跳过 `userdata`/`logs`），避免便携解压、备份还原等带来的只读文件在替换时触发 MoveFile 错误 5。
  - 交互式安装检测到 `FrameGen-Manager-Next.exe` 正在运行时不继续，提示先退出；如果程序以管理员身份运行，提示右键安装程序选择“以管理员身份运行”。
  - 用“创建 → 重命名 → 删除”探针验证目录可写，并逐个用 DELETE 访问检查现有文件能否被重命名（MoveFile 的实际要求）；失败时显示具体路径和“关闭占用程序 / 以管理员身份运行 / 更换目录”的指引，而不是 Inno 的原始 MoveFile 报错。
  - `SetupLogging=yes`，安装日志写入 `%TEMP%\Setup Log *.txt`，便于支持定位。
- 输出：`artifacts/installer-electron/releases/FrameGenManagerNext-<版本>-win-Setup.exe`；每次编译前清空 releases，只保留最新安装包。
- 安装器必须沿用 C# 2.x 的 AppId `{B7E7...}` 并按同一 `DefaultDirName` 升级；旧 C# 的可执行文件、`WebAssets`、`Assets`、`runtimes` 在**安装成功后**再清理，不在安装前用 `*.dll`/`*.json` 通配删除，升级失败时现有安装保持可用；`data`/`userdata` 始终不动。安装版数据固定为 `%LOCALAPPDATA%\FrameGen-Manager-Next`；便携版用 `portable.flag` 选择 `<app>\userdata`，并迁移 C# 的 `<app>\data`。
- 安装包从 `ui-electron/dist/FrameGen-Manager-Next` 取文件，排除 `userdata`。
- `[Files]` 使用 `restartreplace`：目标文件被占用、无法立即替换时登记到重启替换，安装继续完成，不再中断。
- 当前实测（含资产载荷）：解压约 1081MB、便携 zip 约 489MB、安装包约 376MB。不含载荷时约 312MB / 144MB / 101MB，但部署与 SM/DLSS5/ANR 会失败。

## 更新清单

- `build/publish-release-next.ps1`：调用 `publish-electron.ps1`，读取 `rust/Cargo.toml` 工作区版本，计算安装包 SHA-256/大小，输出 `artifacts/release-next/update.json`。
- `urls` 指向 `https://github.com/XiaoQAQ10086/FrameGen-Manager-Next/releases/download/<tag>/<安装包>`；客户端下载时自动展开 `ghfast.top` / `gh-proxy.com` / `ghproxy.net` 镜像，并逐个校验大小与 SHA-256。
- 发布步骤：创建 tag/Release 并上传安装包；把 `update.json` 提交到 `main`，客户端从 raw.githubusercontent.com 读取。
- 必须同时提交两份清单：根目录 `update.json`（Rust + Electron 客户端读取 `main/update.json`）和 `docs/update.json`（C# 2.x 旧客户端读取 `main/docs/update.json`），内容保持一致；只更新其中一份会导致对应版本的用户收不到更新通知。

## 卸载

- 卸载开始前结束 `FrameGen-Manager-Next.exe` 与旧版 `FrameGenManager-Next.exe`，避免文件被占用导致删除不完整。
- 安装版卸载通过 Inno `[UninstallDelete]` 删除 `{app}\userdata`、`{app}\logs`、`{app}\data`、`%APPDATA%` 下 Electron 配置目录，以及 `{%TEMP}%\FrameGen-Manager-Next`（更新安装包暂存）。
- 安装版数据目录 `%LOCALAPPDATA%\FrameGen-Manager-Next`（游戏库、部署备份、设置、缓存、日志）在卸载结束时会弹窗询问是否一并删除；默认选择“是”以不留残留，选择“否”则保留还原游戏文件所需的备份。静默卸载不弹窗、保留数据。
- 卸载器退出后会用一个延迟的 `rmdir` 删除已空的安装目录；只删除空目录，不会动用户放进安装目录的其它文件。
- 便携版不写注册表；删除程序目录即完成卸载。

## 尚未完成

- 发布前资产注入/校验。
- 代码签名。
- 便携包使用 Deflate zip；如需更小可改用 7z/LZMA 或自解压包。

产物均可本地生成；GitHub Release 仍由人工确认后推送。
