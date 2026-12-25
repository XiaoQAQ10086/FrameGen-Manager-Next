use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use fgm_domain::library::{GameEntry, GraphicsApi, LibrarySource};
use serde::{Deserialize, Serialize};

use crate::platform::normalize_display_path_cached;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LibraryCache {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub games: Vec<GameEntry>,
    #[serde(default)]
    pub ignored_ids: Vec<String>,
    #[serde(default)]
    pub target_overrides: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub graphics_api_overrides: BTreeMap<String, GraphicsApi>,
}

impl LibraryCache {
    /// Reads the C# 2.x `library.json` shape. That build stored visible games
    /// in separate `manual`/`scanned` arrays, so the Rust cache rejected it and
    /// the upgraded app showed an empty library.
    pub(crate) fn from_legacy_bytes(bytes: &[u8]) -> Option<Self> {
        let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
        let legacy: CSharpLibrary = serde_json::from_slice(bytes).ok()?;
        let mut cache = legacy.into_cache();
        cache.normalize_paths();
        Some(cache)
    }

    /// Normalizes separators and on-disk casing for every stored path in place.
    /// Returns `true` if any game or override path changed.
    pub(crate) fn normalize_paths(&mut self) -> bool {
        let mut path_cache = HashMap::new();
        let mut changed = false;
        for game in &mut self.games {
            let install = normalize_display_path_cached(&game.install_directory, &mut path_cache);
            if install != game.install_directory {
                game.install_directory = install;
                changed = true;
            }
            let target = normalize_display_path_cached(&game.target_directory, &mut path_cache);
            if target != game.target_directory {
                game.target_directory = target;
                changed = true;
            }
            if let Some(exe) = game.render_exe.as_ref() {
                let normalized = normalize_display_path_cached(exe, &mut path_cache);
                if &normalized != exe {
                    game.render_exe = Some(normalized);
                    changed = true;
                }
            }
        }
        for value in self.target_overrides.values_mut() {
            let normalized = normalize_display_path_cached(Path::new(value), &mut path_cache)
                .to_string_lossy()
                .into_owned();
            if normalized != *value {
                *value = normalized;
                changed = true;
            }
        }
        changed
    }
}

impl Default for LibraryCache {
    fn default() -> Self {
        Self {
            schema_version: default_schema_version(),
            games: Vec::new(),
            ignored_ids: Vec::new(),
            target_overrides: BTreeMap::new(),
            graphics_api_overrides: BTreeMap::new(),
        }
    }
}

const fn default_schema_version() -> u32 {
    1
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CSharpLibrary {
    #[serde(default, alias = "Scanned")]
    scanned: Vec<CSharpGame>,
    #[serde(default, alias = "Manual")]
    manual: Vec<CSharpGame>,
    #[serde(default, alias = "IgnoredIds")]
    ignored_ids: Vec<String>,
    #[serde(default, alias = "TargetOverrides")]
    target_overrides: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CSharpGame {
    #[serde(alias = "Id")]
    id: String,
    #[serde(alias = "Name")]
    name: String,
    #[serde(default, alias = "Launcher")]
    launcher: Option<String>,
    #[serde(default, alias = "InstallDirectory")]
    install_directory: String,
    #[serde(default, alias = "RenderExePath")]
    render_exe_path: Option<String>,
    #[serde(default, alias = "TargetDirectory")]
    target_directory: String,
    #[serde(default, alias = "GraphicsApi")]
    graphics_api: Option<String>,
    #[serde(default, alias = "AppId")]
    app_id: Option<String>,
    #[serde(default, alias = "IsManual")]
    is_manual: bool,
}

impl CSharpLibrary {
    fn into_cache(self) -> LibraryCache {
        let CSharpLibrary {
            scanned,
            manual,
            ignored_ids,
            target_overrides,
        } = self;
        let mut games: Vec<GameEntry> = Vec::with_capacity(manual.len() + scanned.len());
        let mut seen = HashSet::new();
        let entries = manual
            .into_iter()
            .map(|game| (game, true))
            .chain(scanned.into_iter().map(|game| (game, false)));

        for (game, manual) in entries {
            let mut entry = game.into_entry(manual);
            if let Some(path) = target_overrides.get(&entry.id) {
                let executable = PathBuf::from(path);
                if let Some(directory) = executable.parent().map(Path::to_path_buf) {
                    entry.render_exe = Some(executable);
                    entry.target_directory = directory;
                }
            }
            let key = entry
                .install_directory
                .to_string_lossy()
                .to_ascii_lowercase()
                .replace('/', "\\");
            if seen.insert(key) {
                games.push(entry);
            }
        }

        LibraryCache {
            schema_version: default_schema_version(),
            games,
            ignored_ids,
            target_overrides,
            graphics_api_overrides: BTreeMap::new(),
        }
    }
}

impl CSharpGame {
    fn into_entry(self, manual: bool) -> GameEntry {
        let CSharpGame {
            id,
            name,
            launcher,
            install_directory,
            render_exe_path,
            target_directory,
            graphics_api,
            app_id,
            is_manual,
        } = self;
        let render_exe = render_exe_path
            .filter(|path| !path.trim().is_empty())
            .map(PathBuf::from);
        let mut install_directory = PathBuf::from(install_directory);
        let mut target_directory = PathBuf::from(target_directory);
        if install_directory.as_os_str().is_empty() {
            install_directory = target_directory.clone();
        }
        if target_directory.as_os_str().is_empty() {
            target_directory = render_exe
                .as_ref()
                .and_then(|executable| executable.parent().map(Path::to_path_buf))
                .unwrap_or_else(|| install_directory.clone());
        }
        if install_directory.as_os_str().is_empty() {
            install_directory = target_directory.clone();
        }

        GameEntry {
            id,
            name,
            source: map_launcher(launcher.as_deref(), manual),
            install_directory,
            render_exe,
            target_directory,
            graphics_api: map_graphics_api(graphics_api.as_deref()),
            app_id,
            is_manual: manual || is_manual,
        }
    }
}

fn map_launcher(value: Option<&str>, manual: bool) -> LibrarySource {
    match value.map(str::to_ascii_lowercase).as_deref() {
        Some(value) if value.eq_ignore_ascii_case("steam") => LibrarySource::Steam,
        Some(value) if value.eq_ignore_ascii_case("epic") => LibrarySource::Epic,
        Some(value) if value.eq_ignore_ascii_case("wegame") => LibrarySource::WeGame,
        Some(value) if value.eq_ignore_ascii_case("xbox") => LibrarySource::Xbox,
        Some(value) if value.eq_ignore_ascii_case("manual") => LibrarySource::Manual,
        Some(value) if value.eq_ignore_ascii_case("loose") => LibrarySource::Loose,
        _ if manual => LibrarySource::Manual,
        _ => LibrarySource::Loose,
    }
}

fn map_graphics_api(value: Option<&str>) -> GraphicsApi {
    match value.unwrap_or_default().to_ascii_lowercase().as_str() {
        "direct3d12" => GraphicsApi::Dx12,
        "direct3d11" => GraphicsApi::Dx11,
        "direct3d10" => GraphicsApi::Dx10,
        "direct3d9" => GraphicsApi::Dx9,
        "opengl" => GraphicsApi::OpenGl,
        "vulkan" => GraphicsApi::Vulkan,
        _ => GraphicsApi::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEGACY: &[u8] = br#"{
      "schemaVersion": 1,
      "lastScanUtc": "2026-11-01T00:00:00+00:00",
      "scanned": [
        {
          "id": "steam-42",
          "name": "Game",
          "launcher": "steam",
          "installDirectory": "C:\\Games\\Game",
          "renderExePath": "C:\\Games\\Game\\bin\\game.exe",
          "targetDirectory": "C:\\Games\\Game\\bin",
          "graphicsApi": "direct3D12",
          "appId": "42",
          "isManual": false,
          "engine": "unknown"
        }
      ],
      "manual": [
        {
          "id": "manual-1",
          "name": "Manual",
          "launcher": "manual",
          "installDirectory": "D:\\Manual",
          "renderExePath": null,
          "targetDirectory": "D:\\Manual",
          "graphicsApi": "unknown",
          "appId": null,
          "isManual": true
        }
      ],
      "ignoredIds": ["steam-ignored"],
      "targetOverrides": {
        "steam-42": "C:\\Games\\Game\\bin\\shipping.exe"
      }
    }"#;

    #[test]
    fn migrates_csharp_library_and_applies_target_overrides() {
        let cache = LibraryCache::from_legacy_bytes(LEGACY).unwrap();

        assert_eq!(cache.schema_version, 1);
        assert_eq!(cache.games.len(), 2);
        assert_eq!(cache.games[0].id, "manual-1");
        assert!(cache.games[0].is_manual);

        let game = cache
            .games
            .iter()
            .find(|game| game.id == "steam-42")
            .unwrap();
        assert_eq!(game.source, LibrarySource::Steam);
        assert_eq!(game.graphics_api, GraphicsApi::Dx12);
        assert_eq!(game.app_id.as_deref(), Some("42"));
        assert_eq!(
            game.render_exe.as_deref(),
            Some(Path::new("C:\\Games\\Game\\bin\\shipping.exe"))
        );
        assert_eq!(game.target_directory, PathBuf::from("C:\\Games\\Game\\bin"));
        assert_eq!(cache.ignored_ids, vec!["steam-ignored"]);
        assert!(cache.target_overrides.contains_key("steam-42"));
    }

    #[test]
    fn legacy_keeps_manual_first_and_drops_duplicate_install_directories() {
        let legacy = br#"{
          "manual": [
            {
              "id": "manual-1",
              "name": "Manual",
              "launcher": "manual",
              "installDirectory": "C:\\Games\\Same",
              "renderExePath": "C:\\Games\\Same\\game.exe",
              "targetDirectory": "C:\\Games\\Same",
              "graphicsApi": "direct3D11",
              "isManual": true
            }
          ],
          "scanned": [
            {
              "id": "steam-1",
              "name": "Scanned",
              "launcher": "steam",
              "installDirectory": "c:\\games\\same",
              "renderExePath": "C:\\Games\\Same\\game.exe",
              "targetDirectory": "C:\\Games\\Same",
              "graphicsApi": "direct3D11",
              "isManual": false
            }
          ]
        }"#;

        let cache = LibraryCache::from_legacy_bytes(legacy).unwrap();

        assert_eq!(cache.games.len(), 1);
        assert_eq!(cache.games[0].id, "manual-1");
        assert!(cache.games[0].is_manual);
    }

    #[test]
    fn v2_7_4_library_without_graphics_api_overrides_loads_and_omits_empty_field() {
        let v274 = br#"{
          "schemaVersion": 1,
          "games": [],
          "ignoredIds": [],
          "targetOverrides": {}
        }"#;
        let cache: LibraryCache = serde_json::from_slice(v274).unwrap();
        assert!(cache.graphics_api_overrides.is_empty());

        let serialized = serde_json::to_string(&cache).unwrap();
        assert!(!serialized.contains("graphicsApiOverrides"));
    }
}
