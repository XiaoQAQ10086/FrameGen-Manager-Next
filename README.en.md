<p align="center"><img src="docs/images/icon.png" width="96" height="96" alt="FrameGen Manager-Next icon"></p>

# FrameGen Manager-Next

[中文](README.md) | **English**

[![CI](https://github.com/XiaoQAQ10086/FrameGen-Manager-Next/actions/workflows/ci.yml/badge.svg)](https://github.com/XiaoQAQ10086/FrameGen-Manager-Next/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-0078D4)](#requirements)

## What is this

Built with a **Rust core + Electron UI** for Windows:

- **DLSS Frame Generation**: targets NVIDIA RTX 20–50 series GPUs for games with native DLSS Frame Generation support.
- **Frayxel Frame Generation**: works on **any 64-bit GPU** (NVIDIA / AMD / Intel) with **no native DLSS or FSR required**, injecting via OptiScaler to deliver 2×–6× multi-frame generation across DX11 / DX12 / Vulkan games.
- **Smooth Motion**: targets NVIDIA RTX 20 / 30 series GPUs by writing driver profile switches and deploying the unlock component.
- **DLSS5**: powered by ReShade and GITC Uplift, with user-imported render model management and multi-model switching.
- **ANR Frame Generation**: additionally supports GTX 16, RTX 20–50 series, AMD RX 5000–9000 series (including Steam Deck), and Intel Arc GPUs.

FrameGen Manager-Next is a rewrite of the [original FrameGen-Manager](https://github.com/XiaoQAQ10086/FrameGen-Manager), built from scratch as an independent implementation. It scans your game library, safely deploys frame generation, Frayxel, Smooth Motion, DLSS5, ANR, and REFramework components into game folders, and supports hash-verified reversible restore, cross-module one-click batch restore, and clean removal.

It is **not** a frame generation renderer: frame generation itself is performed by the game, the NVIDIA runtime, Frayxel / OptiScaler, and ReShade. This tool only detects, deploys, configures, and cleans up.

![Frame generation page](docs/images/main.png)

## Features

- **Game library scan**: Steam, Epic, Xbox / Microsoft Store, GOG, Ubisoft Connect, EA App / Origin, Riot Games, Battle.net, WeGame, miHoYo / HoYoverse, loose game folders, shortcuts, and the local NVIDIA App game index (automatically filtering common non-game utilities), with smart render-EXE detection, manual game adding, removal/restoration, and manual EXE selection.
- **DLSS Frame Generation**: deploys SM75 / SM86 runtimes for RTX 20–50 series GPUs (bundled `0.4.3-bugfix2`, with direct upstream incremental updates; RTX 40/50 use the PTX kernels), automatic proxy DLL & graphics API recommendation, deployed proxy badges, optimization level, 2X/3X/4X/5X/6X, DLSS / XeSS engine, acceleration mode, Ray Reconstruction, super-resolution mode, and XeSS optical-flow settings. RE Engine games can automatically install REFramework (`dinput8.dll`) with Official Release / Nightly selection and automatic in-place upgrades.
- **Frayxel Frame Generation**: bundles a stripped `OptiScaler + Frayxel 0.7.5` injection pack (upscaling off by default, `FGOutput=FXFG` only) that works on **any 64-bit GPU** without requiring native DLSS / FSR across DX11 / DX12 / Vulkan and SDR / HDR; supports automatic proxy recommendation, Standard / Performance mode, 2×–6× multiplier, custom OptiScaler menu hotkey recording (default `Insert`), live reconfiguration without reinstalling, and clean uninstall (not usable in online multiplayer games with anti-cheat).
- **Smooth Motion**: bundles **`SmoothMotion 3.0.0 Fix 40`**, writing the Smooth Motion switch into the game's NVIDIA driver profile and deploying the unlock component; records previous values before writing, removes components when disabled, and restores original values on restore.
- **DLSS5**: bundles ReShade `6.9.0` (global Vulkan layer supported), GITC Uplift `2.1.0`, and standard shaders (both supporting direct upstream incremental updates and one-click revert to bundled versions), plus a user-imported render model library, overlay hotkey recording, uninstall, and legacy RenoDX cleanup.
- **ANR Frame Generation**: downloads official ANR releases online or imports local zip archives (Full / Addon) with GPU gating and proxy conflict checks.
- **One-click Batch Restore**: unified batch selection across DLSS Frame Generation, Frayxel, Smooth Motion, DLSS5, ANR, and REFramework with strict SHA-256 verification so user-modified files are preserved and reported as conflicts.
- **Asset Manager**: centralized view of all bundled and downloaded asset versions and file manifests, with direct upstream incremental updates (SHA-256 file reuse) and one-click rollback to bundled versions for DLSS Frame Generation, ReShade, GITC Uplift, and REFramework (Release / Nightly).
- **GPU name spoofing**: requests UAC elevation on demand to rename the adapter in the Windows registry from a fixed RTX 50 whitelist while updating driver records; snapshots original values as well as registry ACLs and ownership before writing (automatically restoring permissions afterwards), and supports restoring the driver name or original value. A restart is required.
- **Updates, diagnostics and UI**: multi-mirror in-app updates with GitHub-flavored Markdown release notes, system/light/dark themes, in-app announcements & timeline, structured logs, diagnostic bundle export, and runtime Chinese/English switching.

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
| DLSS Frame Generation (SM86 / SM75) | NVIDIA RTX 20 / 30 / 40 / 50, driver ≥ 580.xx, latest recommended (40/50 use the PTX kernels) | The game supports DLSS Frame Generation | Proxy DLL + `dlssg_sm86` runtime (bundled `0.4.3-bugfix2`, online updatable) + INI | Mutually exclusive with Frayxel / Smooth Motion / ANR; competes for proxy DLLs with DLSS5; anti-cheat risk |
| Frayxel Frame Generation | **Any 64-bit GPU** (NVIDIA / AMD / Intel) | No native DLSS / FSR required; DX11 / DX12 / Vulkan | Proxy DLL + custom `OptiScaler` + `frayxel` runtime (`0.7.5`) + `OptiScaler.ini` | Mutually exclusive with DLSS Frame Generation / Smooth Motion / ANR; competes for proxy DLLs with DLSS5 (can coexist on different slots); **not usable in anti-cheat online games** |
| Smooth Motion | NVIDIA RTX 20 / 30, driver ≥ 616.64 | The NVIDIA driver profile can be written | Driver profile switch + `SmoothMotion 3.0.0 Fix 40` unlock component | Mutually exclusive with DLSS Frame Generation / Frayxel / ANR; not recommended for games with kernel anti-cheat |
| DLSS5 | NVIDIA RTX 20 / 30 / 40 / 50 | The game's graphics API can be hooked by ReShade; render model imported | ReShade (bundled `6.9.0`, online updatable, Vulkan layer supported) + GITC Uplift (`2.1.0`) + shaders + user-imported model | Competes for proxy DLLs with Frame Generation / Frayxel / ANR (can coexist on different slots); works in 32-bit games; anti-cheat risk |
| ANR Full | NVIDIA RTX 20/30/40/50, GTX 16; AMD RX 5000/6000/7000/9000, Steam Deck; Intel Arc A/B | The game already offers DLSS Frame Generation; VC++ 2015-2022 x64 | OptiScaler full + ANR runtime + proxy | Experimental; mutually exclusive with DLSS Frame Generation / Frayxel / Smooth Motion; competes for proxy DLLs with DLSS5; anti-cheat risk |
| ANR Addon | Same as above | The game folder already has `OptiScaler.ini` | Writes to `OptiScaler/custom/Apex Neural Rendering FG/` (or `custom/Apex Neural Rendering FG/`) and changes `[FrameGen]` | Requires OptiScaler; refuses to overwrite another ANR folder |
| REFramework (auxiliary) | Any GPU | RE Engine games only | `dinput8.dll` + revision file | Occupies `dinput8.dll`; other modes must avoid that proxy; supports Official Release / Nightly and automatic in-place upgrades |


## Requirements

- Windows 10 / 11 x64

## Acknowledgements and disclaimer

- Frame generation runtimes, Frayxel, Smooth Motion components, GITC Uplift, ReShade, REFramework and ANR assets come from their respective upstream projects; copyright belongs to the original authors. This repository does not contain those binary assets.
- Frame generation files: <https://github.com/sdli1995/dlssg_for_sm86>
- Frayxel frame generation: <https://github.com/shiquc/Frayxel-Frame-Generation> (injection shell based on OptiScaler: <https://github.com/optiscaler/OptiScaler>)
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
