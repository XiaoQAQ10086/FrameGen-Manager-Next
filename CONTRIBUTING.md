# Contributing

## Scope

FrameGen Manager-Next is a Windows-only frame-generation deployment manager built with a Rust core and an Electron desktop UI. The Rust core is loaded into the Electron main process through a napi-rs native addon; the renderer uses static HTML/CSS/JS through a narrow preload API.

The old `FrameGen Manager` repository is kept for reference and is not modified.

## Build and test

Rust:

```powershell
cd rust
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
cargo build --workspace --release
```

Electron:

```powershell
cd ui-electron
npm ci
npm run lint
npm run build
npm run smoke
```

Full gate:

```powershell
pwsh ./build/verify-rust-electron.ps1
```

Windows desktop builds need the Visual Studio "Desktop development with C++" workload for the napi-rs addon.

## Architecture

```
fgm-domain ← fgm-core ← fgm-infra
                  ↑          ↑
              fgm-ffi    fgm-node
                  ↑          ↑
                CLI      Electron main ← preload ← renderer
```

- `fgm-domain`: models, rules, error codes and pack contracts. No OS or UI dependencies.
- `fgm-core`: use cases and port traits. Depends on domain only.
- `fgm-infra`: Windows, file system, NVAPI, ReShade, network and persistence implementations.
- `fgm-node`: napi-rs mapping and async scheduling only.
- `fgm-ffi`: stable C ABI mapping only.
- `fgm-cli`: headless acceptance entry point.
- `ui-electron`: Electron shell and static renderer modules.

Features live in vertical slices under `fgm-core/src/features/<feature>/`.

## Coding rules

- Rust and Electron track the latest pinned versions; upgrade separately and run the full gate.
- Keep `fgm-domain` and `fgm-core` free of platform crates and `unsafe`; both start with `#![forbid(unsafe_code)]`.
- Do not put user-facing text in Domain/Core. Return structured errors and progress keys; the renderer owns wording.
- Do not hardcode absolute paths. Use `AppPaths` or an injected port.
- Keep files under 400 lines where practical; CI fails above 500.
- Prefer one public type per file.
- Add tests for every rule that can be tested without hardware.
- Do not commit binary assets or pack payloads. Manifests live in `packs/`; payloads are generated under `assets/packs/` and ignored by git.

## Definition of done

- The relevant behavior spec in `docs/behavior/` is updated.
- Rules have Rust unit tests; file-system or OS behavior has integration tests or a documented reason.
- Failure paths map to an `ErrorCode`.
- `cargo fmt`, `cargo clippy -D warnings`, Rust tests, `npm run check` and `npm run test` pass.
- No new hardcoded paths, localized strings in Core, or oversized files.

## Git and release

- Work on a feature branch; keep pull requests focused on one module.
- Commit messages: `<type>(<scope>): <summary>`.
- App and asset-pack versions are independent.
- Build the portable folder first; only build an installer after the maintainer approves it.
- Do not push code, tags, releases or installers without explicit maintainer approval.
- Releases use GitHub Releases and Inno Setup. Verify SHA-256 before publishing.
