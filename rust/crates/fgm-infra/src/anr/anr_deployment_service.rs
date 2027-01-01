use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use fgm_domain::error::{AppError, ErrorCode};

use crate::deployment::{DeploymentEngine, DeploymentFile, DeploymentProgress, RestoreReport};
use crate::hashing::FileHasher;
use crate::paths::AppPaths;

use super::anr_deploy_options::AnrDeployOptions;
use super::anr_package_info::AnrPackageInfo;
use super::anr_package_kind::AnrPackageKind;
use super::anr_package_service::{PROVIDER_DIR_LEGACY_FG, PROVIDER_DIR_UNIFIED};
use super::anr_report::AnrReport;

const PROXY_CANDIDATES: [&str; 3] = ["dxgi.dll", "winmm.dll", "version.dll"];

/// Deploys imported ANR packages through the shared deployment engine.
pub struct AnrDeploymentService;

impl AnrDeploymentService {
    pub fn select_proxy(target_directory: &Path) -> Result<&'static str, AppError> {
        PROXY_CANDIDATES
            .iter()
            .find(|candidate| !is_slot_occupied(target_directory, candidate))
            .copied()
            .ok_or_else(|| {
                AppError::new(ErrorCode::Conflict)
                    .with("reason", "all ANR proxy slots are occupied")
            })
    }

    pub fn deploy(
        package: &AnrPackageInfo,
        target_directory: &Path,
        game_exe: Option<&Path>,
        paths: &AppPaths,
        cancelled: &AtomicBool,
        progress: Option<&dyn DeploymentProgress>,
        proxy: Option<&str>,
    ) -> Result<AnrReport, AppError> {
        Self::deploy_with_options(
            package,
            target_directory,
            game_exe,
            paths,
            cancelled,
            progress,
            proxy,
            &AnrDeployOptions::default(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn deploy_with_options(
        package: &AnrPackageInfo,
        target_directory: &Path,
        game_exe: Option<&Path>,
        paths: &AppPaths,
        cancelled: &AtomicBool,
        progress: Option<&dyn DeploymentProgress>,
        proxy: Option<&str>,
        options: &AnrDeployOptions,
    ) -> Result<AnrReport, AppError> {
        if game_exe.is_some_and(crate::process::GameProcessProbe::is_running) {
            return Err(
                AppError::new(ErrorCode::GameRunning).with("reason", "the game is still running")
            );
        }

        match package.kind {
            AnrPackageKind::Full => deploy_full(
                package,
                target_directory,
                game_exe,
                paths,
                cancelled,
                progress,
                proxy,
                options,
            ),
            AnrPackageKind::Addon => deploy_addon(
                package,
                target_directory,
                game_exe,
                paths,
                cancelled,
                progress,
                options,
            ),
        }
    }

    /// Honours a caller-chosen slot, refusing one that is already taken.
    fn resolve_proxy(target_directory: &Path, proxy: Option<&str>) -> Result<String, AppError> {
        let Some(proxy) = proxy.filter(|value| !value.is_empty()) else {
            return Ok(AnrDeploymentService::select_proxy(target_directory)?.to_string());
        };
        let allowed = PROXY_CANDIDATES
            .iter()
            .any(|candidate| candidate.eq_ignore_ascii_case(proxy));
        if !allowed {
            return Err(
                AppError::new(ErrorCode::InvalidArgument).with("reason", "unknown proxy slot")
            );
        }
        if is_slot_occupied(target_directory, proxy) {
            return Err(AppError::new(ErrorCode::Conflict)
                .with("module", proxy)
                .with("reason", "the chosen proxy slot is already occupied"));
        }
        Ok(proxy.to_string())
    }

    pub fn restore(target_directory: &Path, paths: &AppPaths) -> Result<RestoreReport, AppError> {
        Self::restore_with_exe(target_directory, None, paths)
    }

    pub fn restore_with_exe(
        target_directory: &Path,
        game_exe: Option<&Path>,
        paths: &AppPaths,
    ) -> Result<RestoreReport, AppError> {
        if game_exe.is_some_and(crate::process::GameProcessProbe::is_running) {
            return Err(
                AppError::new(ErrorCode::GameRunning).with("reason", "the game is still running")
            );
        }
        let report = DeploymentEngine::restore_with_options(
            "anr",
            target_directory,
            &paths.backups(),
            &paths.state().join("locks"),
            crate::deployment::RestoreOptions::tolerate_modified_configs(),
        )?;
        if report.conflicts.is_empty() {
            cleanup_anr_runtime_artifacts(target_directory);
        }
        Ok(report)
    }
}

fn cleanup_anr_runtime_artifacts(target_directory: &Path) {
    // ANR's custom provider and runtime logs are owned by this deployment.
    // Parent folders (OptiScaler / custom) are removed only when empty so user
    // files are preserved.
    for relative in [
        "OptiScaler/custom/Apex Neural Rendering",
        "custom/Apex Neural Rendering",
        "OptiScaler/custom/Apex Neural Rendering FG",
        "custom/Apex Neural Rendering FG",
    ] {
        let directory = target_directory.join(relative);
        if directory.is_dir() {
            let _ = std::fs::remove_dir_all(&directory);
            if let Some(parent) = directory.parent()
                && parent.is_dir()
                && std::fs::read_dir(parent).is_ok_and(|mut entries| entries.next().is_none())
            {
                let _ = std::fs::remove_dir(parent);
            }
        }
    }
    for relative in [
        "OptiScaler.log",
        "OptiScaler/anr-vkloader.dll",
        "anr-vkloader.dll",
    ] {
        let _ = std::fs::remove_file(target_directory.join(relative));
    }
    for dir in [
        target_directory.to_path_buf(),
        target_directory.join("OptiScaler"),
    ] {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                if (name.starts_with("nr_fg-")
                    || name.starts_with("anr-")
                    || name.starts_with("anr_"))
                    && name.ends_with(".log")
                {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
        if dir != target_directory
            && dir.is_dir()
            && std::fs::read_dir(&dir).is_ok_and(|mut entries| entries.next().is_none())
        {
            let _ = std::fs::remove_dir(&dir);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn deploy_full(
    package: &AnrPackageInfo,
    target_directory: &Path,
    game_exe: Option<&Path>,
    paths: &AppPaths,
    cancelled: &AtomicBool,
    progress: Option<&dyn DeploymentProgress>,
    proxy: Option<&str>,
    deploy_options: &AnrDeployOptions,
) -> Result<AnrReport, AppError> {
    let proxy = AnrDeploymentService::resolve_proxy(target_directory, proxy)?;
    let files = collect_files(&package.payload_directory)?
        .into_iter()
        .map(|(relative, source)| {
            let role = if relative.to_ascii_lowercase().ends_with(".ini") {
                "config"
            } else if relative.eq_ignore_ascii_case("dxgi.dll") {
                "proxy"
            } else {
                "runtime"
            };
            let target = if relative.eq_ignore_ascii_case("dxgi.dll") {
                proxy.clone()
            } else {
                relative
            };
            match deploy_options.maybe_rewrite_config(&source, &target, true)? {
                Some(file) => Ok(file),
                None => deployment_file(&source, &target, role),
            }
        })
        .collect::<Result<Vec<_>, _>>()?;

    apply(
        &files,
        target_directory,
        game_exe,
        paths,
        cancelled,
        progress,
        &package.version,
        Some(&proxy),
        deploy_options,
    )?;
    Ok(AnrReport {
        kind: AnrPackageKind::Full,
        files_written: files.len(),
        proxy_module: Some(proxy),
    })
}

fn deploy_addon(
    package: &AnrPackageInfo,
    target_directory: &Path,
    game_exe: Option<&Path>,
    paths: &AppPaths,
    cancelled: &AtomicBool,
    progress: Option<&dyn DeploymentProgress>,
    deploy_options: &AnrDeployOptions,
) -> Result<AnrReport, AppError> {
    let ini_path = target_directory.join("OptiScaler.ini");
    if !ini_path.is_file() {
        return Err(AppError::new(ErrorCode::FileNotFound)
            .with("path", ini_path.display().to_string())
            .with(
                "reason",
                "addon packages require an existing OptiScaler.ini",
            ));
    }

    let provider = if package
        .payload_directory
        .join(PROVIDER_DIR_UNIFIED)
        .is_dir()
    {
        PROVIDER_DIR_UNIFIED
    } else {
        PROVIDER_DIR_LEGACY_FG
    };
    let opti_directory = target_directory.join("OptiScaler");
    let custom_rel = if opti_directory.is_dir() {
        format!("OptiScaler/custom/{provider}")
    } else {
        format!("custom/{provider}")
    };
    let custom_source = package.payload_directory.join(provider);
    if target_directory.join(&custom_rel).exists() {
        return Err(AppError::new(ErrorCode::Conflict)
            .with("path", custom_rel)
            .with("reason", "an ANR custom provider already exists"));
    }

    let mut files = collect_files(&custom_source)?
        .into_iter()
        .map(|(relative, source)| {
            let role = if relative.to_ascii_lowercase().ends_with(".ini") {
                "config"
            } else {
                "addon"
            };
            let target = format!("{custom_rel}/{relative}");
            match deploy_options.maybe_rewrite_config(&source, &target, false)? {
                Some(file) => Ok(file),
                None => deployment_file(&source, &target, role),
            }
        })
        .collect::<Result<Vec<_>, _>>()?;

    let text = std::fs::read_to_string(&ini_path).map_err(|error| {
        AppError::new(ErrorCode::Internal)
            .with("path", ini_path.display().to_string())
            .with("reason", error.to_string())
    })?;
    files.push(deploy_options.apply_to_addon_optiscaler_ini(
        &text,
        provider,
        provider == PROVIDER_DIR_UNIFIED,
    ));

    apply(
        &files,
        target_directory,
        game_exe,
        paths,
        cancelled,
        progress,
        &package.version,
        None,
        deploy_options,
    )?;
    Ok(AnrReport {
        kind: AnrPackageKind::Addon,
        files_written: files.len(),
        proxy_module: None,
    })
}

fn is_slot_occupied(target_directory: &Path, candidate: &str) -> bool {
    let path = target_directory.join(candidate);
    path.is_file() && !crate::platform::is_microsoft_module(&path)
}

#[allow(clippy::too_many_arguments)]
fn apply(
    files: &[DeploymentFile],
    target_directory: &Path,
    game_exe: Option<&Path>,
    paths: &AppPaths,
    cancelled: &AtomicBool,
    progress: Option<&dyn DeploymentProgress>,
    version: &str,
    proxy: Option<&str>,
    deploy_options: &AnrDeployOptions,
) -> Result<(), AppError> {
    let mut options = BTreeMap::new();
    if let Some(proxy) = proxy {
        options.insert("proxySlot".to_string(), proxy.to_string());
    }
    deploy_options.record_in_manifest(&mut options);
    DeploymentEngine::apply(
        files,
        target_directory,
        "anr",
        "anr",
        version,
        &options,
        &[],
        game_exe,
        &paths.backups(),
        &paths.state().join("locks"),
        cancelled,
        progress,
    )?;
    Ok(())
}

fn collect_files(root: &Path) -> Result<Vec<(String, PathBuf)>, AppError> {
    let mut files = Vec::new();
    let mut stack = vec![(root.to_path_buf(), String::new())];
    while let Some((directory, prefix)) = stack.pop() {
        let entries = std::fs::read_dir(&directory).map_err(|error| {
            AppError::new(ErrorCode::Internal)
                .with("path", directory.display().to_string())
                .with("reason", error.to_string())
        })?;
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let relative = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            if path.is_dir() {
                stack.push((path, relative));
            } else if path.is_file() {
                files.push((relative, path));
            }
        }
    }
    files.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(files)
}

fn deployment_file(source: &Path, target: &str, role: &str) -> Result<DeploymentFile, AppError> {
    let sha256 = FileHasher::sha256_file(source)?;
    let size = std::fs::metadata(source)
        .map_err(|error| {
            AppError::new(ErrorCode::Internal)
                .with("path", source.display().to_string())
                .with("reason", error.to_string())
        })?
        .len() as i64;
    Ok(DeploymentFile {
        relative_path: target.to_string(),
        source: Some(source.to_path_buf()),
        content: None,
        sha256,
        size,
        role: role.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn fixture(name: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!("fgm-anr-{name}-{stamp}"));
        std::fs::create_dir_all(&directory).unwrap();
        directory
    }

    #[test]
    fn honours_an_explicit_free_proxy_slot() {
        let directory = fixture("free");
        let proxy = AnrDeploymentService::resolve_proxy(&directory, Some("winmm.dll")).unwrap();
        assert_eq!(proxy, "winmm.dll");
        let _ = std::fs::remove_dir_all(directory);
    }

    #[test]
    fn rejects_an_occupied_proxy_slot() {
        let directory = fixture("occupied");
        std::fs::write(directory.join("dxgi.dll"), b"original").unwrap();
        let error = AnrDeploymentService::resolve_proxy(&directory, Some("dxgi.dll")).unwrap_err();
        assert_eq!(error.code, ErrorCode::Conflict);
        let _ = std::fs::remove_dir_all(directory);
    }

    #[test]
    fn rejects_an_unknown_proxy_slot() {
        let directory = fixture("unknown");
        let error = AnrDeploymentService::resolve_proxy(&directory, Some("d3d12.dll")).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
        let _ = std::fs::remove_dir_all(directory);
    }

    #[test]
    fn selects_the_first_free_slot() {
        let directory = fixture("auto");
        std::fs::write(directory.join("dxgi.dll"), b"original").unwrap();
        let proxy = AnrDeploymentService::select_proxy(&directory).unwrap();
        assert_eq!(proxy, "winmm.dll");
        let _ = std::fs::remove_dir_all(directory);
    }

    #[cfg(windows)]
    #[test]
    fn allows_slot_containing_microsoft_dll() {
        let directory = fixture("ms-allowed");
        let system32 = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        std::fs::copy(system32.join("version.dll"), directory.join("dxgi.dll")).unwrap();

        let proxy = AnrDeploymentService::resolve_proxy(&directory, Some("dxgi.dll")).unwrap();
        assert_eq!(proxy, "dxgi.dll");
        let _ = std::fs::remove_dir_all(directory);
    }
}
