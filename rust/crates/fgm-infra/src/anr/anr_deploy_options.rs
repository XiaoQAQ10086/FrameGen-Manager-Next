use std::collections::BTreeMap;
use std::path::Path;

use fgm_domain::error::{AppError, ErrorCode};
use fgm_domain::ini::IniDocument;

use crate::deployment::DeploymentFile;
use crate::hashing::sha256_hex;

/// Controls whether ANR replaces DX12 upscaling/RR or only provides Frame Generation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AnrUpscalerMode {
    /// Use ANR Super Resolution + Ray Reconstruction (upstream 0.2.x default).
    #[default]
    Anr,
    /// Leave upscaling to OptiScaler `auto` / native NVIDIA DLSS (`sr=0`, `rr=0`).
    Auto,
}

impl AnrUpscalerMode {
    pub fn parse(raw: &str) -> Result<Self, AppError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "anr" => Ok(Self::Anr),
            "auto" | "fgonly" | "fg-only" => Ok(Self::Auto),
            _ => Err(AppError::new(ErrorCode::InvalidArgument)
                .with("field", "upscalerMode")
                .with("reason", "expected anr or auto")),
        }
    }

    pub const fn wire_value(self) -> &'static str {
        match self {
            Self::Anr => "anr",
            Self::Auto => "auto",
        }
    }
}

/// Controls which color buffer ANR Frame Generation interpolates from (`hud_input` in `nr_fg.ini`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AnrHudInput {
    /// Prefer the game's HUD-less color buffer (recommended default).
    #[default]
    Auto,
    /// Interpolate from the backbuffer with HUD (workaround for missing world markers).
    Backbuffer,
}

impl AnrHudInput {
    pub fn parse(raw: &str) -> Result<Self, AppError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "auto" => Ok(Self::Auto),
            "backbuffer" => Ok(Self::Backbuffer),
            _ => Err(AppError::new(ErrorCode::InvalidArgument)
                .with("field", "hudInput")
                .with("reason", "expected auto or backbuffer")),
        }
    }

    pub const fn wire_value(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Backbuffer => "backbuffer",
        }
    }
}

/// User-configurable deployment options for ANR packages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnrDeployOptions {
    pub upscaler_mode: AnrUpscalerMode,
    /// Generated frames per real frame exposed to the game (`1..=5`, i.e., `2x..=6x`).
    pub max_generated: u8,
    pub hud_input: AnrHudInput,
}

impl Default for AnrDeployOptions {
    fn default() -> Self {
        Self {
            upscaler_mode: AnrUpscalerMode::Anr,
            max_generated: 5,
            hud_input: AnrHudInput::Auto,
        }
    }
}

impl AnrDeployOptions {
    pub fn from_wire(
        upscaler_mode: Option<&str>,
        max_generated: Option<u8>,
        hud_input: Option<&str>,
    ) -> Result<Self, AppError> {
        let upscaler_mode = match upscaler_mode {
            Some(value) => AnrUpscalerMode::parse(value)?,
            None => AnrUpscalerMode::default(),
        };
        let max_generated = match max_generated {
            Some(value) if (1..=5).contains(&value) => value,
            Some(_) => {
                return Err(AppError::new(ErrorCode::InvalidArgument)
                    .with("field", "maxGenerated")
                    .with("reason", "expected integer between 1 and 5"));
            }
            None => 5,
        };
        let hud_input = match hud_input {
            Some(value) => AnrHudInput::parse(value)?,
            None => AnrHudInput::default(),
        };
        Ok(Self {
            upscaler_mode,
            max_generated,
            hud_input,
        })
    }

    pub fn record_in_manifest(&self, target: &mut BTreeMap<String, String>) {
        target.insert(
            "upscalerMode".to_string(),
            self.upscaler_mode.wire_value().to_string(),
        );
        target.insert("maxGenerated".to_string(), self.max_generated.to_string());
        target.insert(
            "hudInput".to_string(),
            self.hud_input.wire_value().to_string(),
        );
    }

    pub fn maybe_rewrite_config(
        &self,
        source: &Path,
        target: &str,
        rewrite_optiscaler: bool,
    ) -> Result<Option<DeploymentFile>, AppError> {
        let lower = target.to_ascii_lowercase();
        let is_opti = rewrite_optiscaler && lower == "optiscaler.ini";
        let is_sr = lower == "anr_sr.ini" || lower.ends_with("/anr_sr.ini");
        let is_fg = lower == "nr_fg.ini" || lower.ends_with("/nr_fg.ini");
        if !is_opti && !is_sr && !is_fg {
            return Ok(None);
        }
        let text = std::fs::read_to_string(source).map_err(|error| {
            AppError::new(ErrorCode::Internal)
                .with("path", source.display().to_string())
                .with("reason", error.to_string())
        })?;
        let content = if is_opti {
            self.apply_to_full_optiscaler_ini(&text)
        } else if is_sr {
            self.apply_to_anr_sr_ini(&text)
        } else {
            self.apply_to_nr_fg_ini(&text)
        };
        Ok(Some(in_memory_config(target, content)))
    }

    pub fn apply_to_full_optiscaler_ini(&self, text: &str) -> Vec<u8> {
        let line_ending = detect_line_ending(text);
        let mut document = IniDocument::parse(text);
        if self.upscaler_mode == AnrUpscalerMode::Auto {
            document.set_value("Upscalers", "Dx12Upscaler", "auto");
        }
        document.to_text(line_ending).into_bytes()
    }

    pub fn apply_to_addon_optiscaler_ini(
        &self,
        text: &str,
        provider: &str,
        is_unified: bool,
    ) -> DeploymentFile {
        let line_ending = detect_line_ending(text);
        let mut document = IniDocument::parse(text);
        if is_unified {
            let upscaler = match self.upscaler_mode {
                AnrUpscalerMode::Anr => provider,
                AnrUpscalerMode::Auto => "auto",
            };
            document.set_value("Upscalers", "Dx12Upscaler", upscaler);
            document.set_value("FrameGen", "DisableHudless", "false");
            document.set_value("FSR", "FsrAgilitySDKUpgrade", "false");
            document.set_value("DRS", "DrsMinOverrideEnabled", "true");
            document.set_value("DRS", "DrsMaxOverrideEnabled", "auto");
        }
        document.set_value("FrameGen", "FGInput", "nvngxfg");
        document.set_value("FrameGen", "FGNvngxReplacement", provider);
        in_memory_config("OptiScaler.ini", document.to_text(line_ending).into_bytes())
    }

    pub fn apply_to_anr_sr_ini(&self, text: &str) -> Vec<u8> {
        let line_ending = detect_line_ending(text);
        let mut document = IniDocument::parse(text);
        let enabled = match self.upscaler_mode {
            AnrUpscalerMode::Anr => "1",
            AnrUpscalerMode::Auto => "0",
        };
        document.set_value("", "sr", enabled);
        document.set_value("", "rr", enabled);
        document.to_text(line_ending).into_bytes()
    }

    pub fn apply_to_nr_fg_ini(&self, text: &str) -> Vec<u8> {
        let line_ending = detect_line_ending(text);
        let mut document = IniDocument::parse(text);
        document.set_value("", "max_generated", &self.max_generated.to_string());
        document.set_value("", "hud_input", self.hud_input.wire_value());
        document.to_text(line_ending).into_bytes()
    }
}

fn in_memory_config(target: &str, content: Vec<u8>) -> DeploymentFile {
    let sha256 = sha256_hex(&content);
    let size = content.len() as i64;
    DeploymentFile {
        relative_path: target.to_string(),
        source: None,
        content: Some(content),
        sha256,
        size,
        role: "config".to_string(),
    }
}

fn detect_line_ending(text: &str) -> &'static str {
    if text.contains("\r\n") { "\r\n" } else { "\n" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_wire_options_and_rejects_invalid_values() {
        let opts = AnrDeployOptions::from_wire(Some("auto"), Some(3), Some("backbuffer")).unwrap();
        assert_eq!(opts.upscaler_mode, AnrUpscalerMode::Auto);
        assert_eq!(opts.max_generated, 3);
        assert_eq!(opts.hud_input, AnrHudInput::Backbuffer);

        assert_eq!(
            AnrDeployOptions::from_wire(Some("invalid"), None, None)
                .unwrap_err()
                .code,
            ErrorCode::InvalidArgument
        );
        assert_eq!(
            AnrDeployOptions::from_wire(None, Some(0), None)
                .unwrap_err()
                .code,
            ErrorCode::InvalidArgument
        );
        assert_eq!(
            AnrDeployOptions::from_wire(None, Some(6), None)
                .unwrap_err()
                .code,
            ErrorCode::InvalidArgument
        );
        assert_eq!(
            AnrDeployOptions::from_wire(None, None, Some("other"))
                .unwrap_err()
                .code,
            ErrorCode::InvalidArgument
        );
    }

    #[test]
    fn rewrites_sectionless_anr_sr_and_nr_fg_inis() {
        let opts = AnrDeployOptions::from_wire(Some("auto"), Some(2), Some("backbuffer")).unwrap();
        let sr_out =
            String::from_utf8(opts.apply_to_anr_sr_ini("; comment\nsr = 1\nrr = 1\n")).unwrap();
        assert!(sr_out.contains("sr=0"));
        assert!(sr_out.contains("rr=0"));

        let fg_out = String::from_utf8(
            opts.apply_to_nr_fg_ini("max_generated = 5\nhud_input = auto\nscene_cut = 1\n"),
        )
        .unwrap();
        assert!(fg_out.contains("max_generated=2"));
        assert!(fg_out.contains("hud_input=backbuffer"));
        assert!(fg_out.contains("scene_cut = 1"));
    }
}
