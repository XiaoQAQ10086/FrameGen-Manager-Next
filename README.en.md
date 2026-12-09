<p align="center"><img src="docs/images/icon.png" width="96" height="96" alt="FrameGen Manager-Next icon"></p>

# FrameGen Manager-Next

[中文](README.md) | **English**

[![CI](https://github.com/XiaoQAQ10086/FrameGen-Manager-Next/actions/workflows/ci.yml/badge.svg)](https://github.com/XiaoQAQ10086/FrameGen-Manager-Next/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-0078D4)](#requirements)

## What is this

Built with a **Rust core + Electron UI** for Windows: primarily targets NVIDIA RTX 20–50 series GPUs to deploy frame generation, along with DLSS5 / ReShade (user-imported render models) and Smooth Motion for RTX 20 / 30 series. ANR frame generation adds support for GTX 16, RTX 20–50 series, AMD RX 5000–9000 series (including Steam Deck), and Intel Arc GPUs.

FrameGen Manager-Next is a rewrite of the [original FrameGen-Manager](https://github.com/XiaoQAQ10086/FrameGen-Manager), built from scratch as an independent implementation. It scans your game library, safely deploys frame generation, Smooth Motion, DLSS5, ANR, and REFramework components into game folders, and supports hash-verified reversible restore and cleanup.

It is **not** a frame generation renderer: frame generation itself is performed by the game, the NVIDIA runtime and ReShade. This tool only detects, deploys, configures and cleans up.

![Frame generation page](docs/images/main.png)

## Features

- **Game library scan**: Steam, Epic, Xbox / Microsoft Store, GOG, Ubisoft Connect, EA App / Origin, Riot Games, Battle.net, WeGame, miHoYo / HoYoverse, loose game folders, shortcuts, and the local NVIDIA App game index (automatically filtering common non-game utilities), with manual game adding, removal/restoration, and manual selection of the executable a game actually launches.
- **Frame generation deployment**: deploys SM75 / SM86 runtimes for RTX 20–50 series GPUs (current assets `0.4.3-bugfix2`; RTX 40/50 use the PTX kernels), with proxy slot conflict avoidance, optimization level, 2X/3X/4X/5X/6X, DLSS / XeSS engine, acceleration mode, Ray Reconstruction, super-resolution mode and XeSS optical-flow settings. Deployments can be restored; files modified by the user are kept and reported as conflicts. RE Engine games can automatically install REFramework (`dinput8.dll`) and upgrade bundled nightlies in place.
- **Smooth Motion**: writes the Smooth Motion switch into the game's driver profile and deploys the unlock component. The previous value is recorded before writing, the component is removed when disabled, and the original value is restored on restore.
- **GPU name spoofing**: requests UAC elevation on demand to rename the adapter in the Windows registry from a fixed RTX 50 whitelist while updating driver records; snapshots original values as well as registry ACLs and ownership before writing (automatically restoring permissions afterwards), and supports restoring the driver name or original value. A restart is required.
- **DLSS5 / ReShade**: offline extraction and installation of the ReShade `6.8.0` module (global Vulkan layer supported), GITC Uplift `2.1.0` components, and standard shaders; includes a user-imported render model library with multi-model switching, overlay hotkey recording, uninstall, and legacy RenoDX cleanup.
- **ANR frame generation**: downloads official ANR releases online or imports local zip archives (Full / Addon) with GPU gating and proxy conflict checks.
- **Updates, diagnostics and UI**: multi-mirror in-app updates with GitHub-flavored Markdown release notes, online incremental asset-pack updates (SHA-256 file reuse and app version gating), system/light/dark themes, in-app announcements & timeline, structured logs, diagnostic bundle export, and runtime Chinese/English switching.

| Smooth Motion | DLSS5 / ReShade |
|---|---|
| ![Smooth Motion page](docs/images/smooth-motion.png) | ![DLSS5 page](docs/images/dlss5.png) |

| ANR Frame Generation | About & Themes |
|---|---|
| ![ANR page](docs/images/anr.png) | ![About page](docs/images/about.png) |

## Why the original project was rewritten

As FrameGen-Manager grew and went through long-term iteration, structural problems became visible: blurred module boundaries, tight coupling between UI and core logic, and drifting public contracts. These made long-term maintenance increasingly difficult. The rewrite cleanly separates the Rust core (`fgm-domain` / `fgm-core` / `fgm-infra` / napi-rs) from the Electron shell.

## Mode comparison

| Mode | GPUs | Game / system requirements | What gets deployed | Conflicts and limitations |
|---|---|---|---|---|
| Frame generation (SM86 / SM75) | NVIDIA RTX 20 / 30 / 40 / 50, driver ≥ 580.xx, latest recommended (40/50 use the PTX kernels) | The game supports DLSS Frame Generation | Proxy DLL + `dlssg_sm86` runtime (`0.4.3-bugfix2`) + INI | Mutually exclusive with Smooth Motion / ANR; competes for proxy DLLs with DLSS5; anti-cheat risk |
| Smooth Motion | NVIDIA RTX 20 / 30, driver ≥ 616.64 | The NVIDIA driver profile can be written | Driver profile switch + `version.dll` unlock component | Mutually exclusive with frame generation / ANR; not recommended for games with kernel anti-cheat |
| DLSS5 / ReShade | NVIDIA RTX 20 / 30 / 40 / 50 | The game's graphics API can be hooked by ReShade; render model imported | ReShade (or Vulkan layer) + GITC Uplift + shaders + user-imported model | Competes for proxy DLLs with frame generation/ANR; works in 32-bit games; anti-cheat risk |
| ANR Full | NVIDIA RTX 20/30/40/50, GTX 16; AMD RX 5000/6000/7000/9000, Steam Deck; Intel Arc A/B | The game already offers DLSS Frame Generation; VC++ 2015-2022 x64 | OptiScaler full + ANR runtime + proxy | Experimental; mutually exclusive with frame generation/Smooth Motion; competes for proxy DLLs with DLSS5; anti-cheat risk |
| ANR Addon | Same as above | The game folder already has `OptiScaler.ini` | Writes to `OptiScaler/custom/Apex Neural Rendering FG/` (or `custom/Apex Neural Rendering FG/`) and changes `[FrameGen]` | Requires OptiScaler; refuses to overwrite another ANR folder |
| REFramework (auxiliary) | Any GPU | RE Engine games only | `dinput8.dll` + revision file | Occupies `dinput8.dll`; frame generation must avoid that proxy; supports automatic in-place nightly upgrades |


## Requirements

- Windows 10 / 11 x64

## Acknowledgements and disclaimer

- Frame generation runtimes, Smooth Motion components, GITC Uplift, ReShade, REFramework and ANR assets come from their respective upstream projects; copyright belongs to the original authors. This repository does not contain those binary assets.
- Frame generation files: <https://github.com/sdli1995/dlssg_for_sm86>
- Smooth Motion files: <https://github.com/pipotoufikxyz-lgtm/dlssg_for_sm86-MFG-version>
- DLSS5 plugin: <https://github.com/ghostinthecamera/GITC-Uplift>
- ReShade: <https://github.com/crosire/reshade>
- REFramework: <https://github.com/praydog/REFramework>
- DLSS5 model/render files for RTX 20 / 30 series were collected from the internet: <https://www.bilibili.com/video/BV1hXaA6jEDJ/>
- ANR frame generation: <https://github.com/apex-compute/ANR> (Full package bundles OptiScaler: <https://github.com/optiscaler/OptiScaler>)
- This is a community tool, not affiliated with NVIDIA, Intel or ReShade. No official support or warranty is provided.
- Check the game's terms of service and anti-cheat policy before use; do not deploy injected components into games with kernel anti-cheat.

## Feedback

If you run into problems or have suggestions, join our Tencent QQ groups: **1125445047** (group 2: **181592939**).

## License

Project code is licensed under the [MIT License](LICENSE).
