use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use fgm_domain::error::AppError;

use crate::platform::registry::{HKEY_CURRENT_USER, read_dword};
use crate::process::{GameProcessProbe, ProcessLauncher};

use super::steam_locator::SteamLocator;

const COLD_START_POLL_INTERVAL: Duration = Duration::from_secs(2);
const COLD_START_MAX_POLLS: u32 = 60;
const COLD_START_SETTLE_POLLS: u32 = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SteamLaunchState {
    pub(crate) steam_running: bool,
    pub(crate) active_user: u32,
    pub(crate) running_app_id: u32,
    pub(crate) app_running: bool,
    pub(crate) app_updating: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ColdStartDecision {
    Wait,
    RetryOnceAndStop,
    Stop,
}

/// Launches a Steam app via `steam://rungameid/<app_id>` while avoiding repeat
/// "Launching game..." popups once Steam is active or the game has started.
pub(crate) fn launch_steam_app(
    app_id: &str,
    executable: Option<PathBuf>,
    install_directory: PathBuf,
) -> Result<(), AppError> {
    let initial_state = read_steam_launch_state(app_id);
    if !initial_state.steam_running
        && let Some(root) = SteamLocator::locate()
    {
        let _ = Command::new(root.join("steam.exe")).arg("-silent").spawn();
    }

    let url = format!("steam://rungameid/{app_id}");
    ProcessLauncher::open_protocol(&url)?;

    // Only cold-start or unauthenticated Steam sessions drop the initial
    // rungameid at the login prompt. When Steam is already running and signed in,
    // Steam owns the launch lifecycle and repeating the URI would pop up a
    // redundant "Launching game..." window inside the running game.
    if !needs_cold_start_watch(initial_state) {
        return Ok(());
    }

    let app_id_owned = app_id.to_string();
    let numeric_app_id = app_id.parse::<u32>().unwrap_or(0);
    std::thread::spawn(move || {
        let mut settled_ticks = 0_u32;
        for _ in 0..COLD_START_MAX_POLLS {
            std::thread::sleep(COLD_START_POLL_INTERVAL);
            let state = read_steam_launch_state(&app_id_owned);
            let process_running =
                is_game_process_running(executable.as_deref(), &install_directory);
            let (decision, next_ticks) = evaluate_cold_start_step(
                numeric_app_id,
                state,
                process_running,
                settled_ticks,
                COLD_START_SETTLE_POLLS,
            );
            settled_ticks = next_ticks;
            match decision {
                ColdStartDecision::Wait => {}
                ColdStartDecision::RetryOnceAndStop => {
                    let _ = ProcessLauncher::open_protocol(&url);
                    break;
                }
                ColdStartDecision::Stop => break,
            }
        }
    });

    Ok(())
}

pub(crate) fn needs_cold_start_watch(state: SteamLaunchState) -> bool {
    !(state.steam_running && state.active_user != 0)
}

pub(crate) fn evaluate_cold_start_step(
    app_id: u32,
    state: SteamLaunchState,
    game_process_running: bool,
    settled_ticks: u32,
    settle_threshold: u32,
) -> (ColdStartDecision, u32) {
    let app_active = (app_id != 0 && state.running_app_id == app_id)
        || state.app_running
        || state.app_updating
        || game_process_running;
    if app_active {
        return (ColdStartDecision::Stop, settled_ticks);
    }

    if state.steam_running && state.active_user != 0 {
        let next = settled_ticks.saturating_add(1);
        if next >= settle_threshold {
            return (ColdStartDecision::RetryOnceAndStop, next);
        }
        return (ColdStartDecision::Wait, next);
    }

    (ColdStartDecision::Wait, 0)
}

fn is_game_process_running(executable: Option<&Path>, install_directory: &Path) -> bool {
    executable.is_some_and(GameProcessProbe::is_running)
        || GameProcessProbe::is_directory_running(install_directory)
}

fn read_steam_launch_state(app_id: &str) -> SteamLaunchState {
    let app_key = format!("Software\\Valve\\Steam\\Apps\\{app_id}");
    SteamLaunchState {
        steam_running: GameProcessProbe::is_name_running("steam.exe"),
        active_user: read_dword(
            HKEY_CURRENT_USER,
            "Software\\Valve\\Steam\\ActiveProcess",
            "ActiveUser",
        )
        .unwrap_or(0),
        running_app_id: read_dword(HKEY_CURRENT_USER, "Software\\Valve\\Steam", "RunningAppID")
            .unwrap_or(0),
        app_running: read_dword(HKEY_CURRENT_USER, &app_key, "Running").unwrap_or(0) != 0,
        app_updating: read_dword(HKEY_CURRENT_USER, &app_key, "Updating").unwrap_or(0) != 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_cold_start_watch_when_steam_is_running_and_logged_in() {
        let state = SteamLaunchState {
            steam_running: true,
            active_user: 123_456,
            ..Default::default()
        };
        assert!(!needs_cold_start_watch(state));
    }

    #[test]
    fn enables_cold_start_watch_when_steam_is_not_logged_in() {
        assert!(needs_cold_start_watch(SteamLaunchState::default()));
        assert!(needs_cold_start_watch(SteamLaunchState {
            steam_running: true,
            active_user: 0,
            ..Default::default()
        }));
    }

    #[test]
    fn cold_start_stops_without_retrying_once_steam_or_process_reports_active() {
        let state = SteamLaunchState {
            steam_running: true,
            active_user: 123_456,
            app_running: true,
            ..Default::default()
        };
        assert_eq!(
            evaluate_cold_start_step(730, state, false, 1, 3),
            (ColdStartDecision::Stop, 1)
        );

        let updating = SteamLaunchState {
            steam_running: true,
            active_user: 123_456,
            app_updating: true,
            ..Default::default()
        };
        assert_eq!(
            evaluate_cold_start_step(730, updating, false, 1, 3),
            (ColdStartDecision::Stop, 1)
        );

        let running_id = SteamLaunchState {
            steam_running: true,
            active_user: 123_456,
            running_app_id: 730,
            ..Default::default()
        };
        assert_eq!(
            evaluate_cold_start_step(730, running_id, false, 1, 3),
            (ColdStartDecision::Stop, 1)
        );

        let process_only = SteamLaunchState {
            steam_running: true,
            active_user: 123_456,
            ..Default::default()
        };
        assert_eq!(
            evaluate_cold_start_step(730, process_only, true, 0, 3),
            (ColdStartDecision::Stop, 0)
        );
    }

    #[test]
    fn cold_start_waits_for_login_then_retries_once_when_unlaunched() {
        let logged_out = SteamLaunchState {
            steam_running: true,
            active_user: 0,
            ..Default::default()
        };
        assert_eq!(
            evaluate_cold_start_step(730, logged_out, false, 0, 3),
            (ColdStartDecision::Wait, 0)
        );

        let logged_in = SteamLaunchState {
            steam_running: true,
            active_user: 123_456,
            ..Default::default()
        };
        assert_eq!(
            evaluate_cold_start_step(730, logged_in, false, 0, 3),
            (ColdStartDecision::Wait, 1)
        );
        assert_eq!(
            evaluate_cold_start_step(730, logged_in, false, 1, 3),
            (ColdStartDecision::Wait, 2)
        );
        assert_eq!(
            evaluate_cold_start_step(730, logged_in, false, 2, 3),
            (ColdStartDecision::RetryOnceAndStop, 3)
        );
    }
}
