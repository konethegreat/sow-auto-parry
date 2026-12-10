use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

fn default_true() -> bool {
    true
}

fn default_perfect_pct() -> u32 {
    crate::combat_assist::DEFAULT_PERFECT_WINDOW_PCT
}

fn default_counter_action() -> u32 {
    crate::combat_assist::DEFAULT_COUNTER_ACTION
}

fn default_dodge_action() -> u32 {
    crate::combat_assist::DEFAULT_DODGE_ACTION
}

fn default_toggle_vk() -> u32 {
    0x24 // VK_HOME
}

fn default_eject_vk() -> u32 {
    0x23 // VK_END (used with CTRL)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AssistMode {
    Off,
    FullAuto,
    AssistOnly,
}

impl Default for AssistMode {
    fn default() -> Self {
        Self::FullAuto
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModConfig {
    /// Enable Auto Perfect Parry (Fatal Counter) on counterable enemy attacks.
    #[serde(default = "default_true")]
    pub auto_parry: bool,
    /// Enable Auto Dodge on unblockable (red) enemy attacks.
    #[serde(default = "default_true")]
    pub auto_dodge: bool,
    /// FullAuto = always triggers, AssistOnly = only if you did not press it yourself, Off = disabled.
    #[serde(default)]
    pub parry_mode: AssistMode,
    /// FullAuto = always triggers, AssistOnly = only if you did not press it yourself, Off = disabled.
    #[serde(default)]
    pub dodge_mode: AssistMode,
    /// Percentage of the prompt window to wait before firing Counter (default: 45% = Fatal/Perfect Counter sweet spot).
    #[serde(default = "default_perfect_pct")]
    pub perfect_window_pct: u32,
    /// Extra reaction delay in milliseconds added on top of the timing percentage (0..180).
    #[serde(default)]
    pub reaction_delay_ms: u32,
    /// Native EActions index for Counter (default: 0x6C = CombatPrimary02 / Triangle / Y / RMB).
    #[serde(default = "default_counter_action")]
    pub counter_action_id: u32,
    /// Native EActions index for Dodge (default: 0x6E = CombatPrimary04 / Cross / A / Space).
    #[serde(default = "default_dodge_action")]
    pub dodge_action_id: u32,
    /// Invert counterable vs unblockable prompt detection if needed.
    #[serde(default)]
    pub swap_prompt_kind: bool,
    /// Set to false to run 100% headless with no DX11 overlay hook (configure via this TOML file only).
    #[serde(default = "default_true")]
    pub enable_overlay: bool,
    /// Virtual-Key code to toggle the in-game menu (default: 0x24 = HOME; F11 also toggles).
    #[serde(default = "default_toggle_vk")]
    pub toggle_vk: u32,
    /// Virtual-Key code used with CTRL to cleanly unload the DLL (default: 0x23 = END).
    #[serde(default = "default_eject_vk")]
    pub eject_vk: u32,
}

impl Default for ModConfig {
    fn default() -> Self {
        Self {
            auto_parry: true,
            auto_dodge: true,
            parry_mode: AssistMode::FullAuto,
            dodge_mode: AssistMode::FullAuto,
            perfect_window_pct: default_perfect_pct(),
            reaction_delay_ms: 0,
            counter_action_id: default_counter_action(),
            dodge_action_id: default_dodge_action(),
            swap_prompt_kind: false,
            enable_overlay: true,
            toggle_vk: default_toggle_vk(),
            eject_vk: default_eject_vk(),
        }
    }
}

impl ModConfig {
    pub fn default_path() -> PathBuf {
        PathBuf::from("plugins").join("sow_auto_parry.toml")
    }

    pub fn load_or_create(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text).unwrap_or_default(),
            Err(_) => {
                let cfg = Self::default();
                let _ = cfg.save(path);
                cfg
            }
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let header = "# Shadow of War: Auto Perfect Parry & Auto Dodge\n\
                      # Edit this file or press HOME (or F11) in-game to configure live.\n\
                      # Set enable_overlay = false to run completely headless with zero DX11 hook.\n\n";
        let body = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, format!("{header}{body}")).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_round_trips_toml() {
        let cfg = ModConfig::default();
        let text = toml::to_string_pretty(&cfg).unwrap();
        let parsed: ModConfig = toml::from_str(&text).unwrap();
        assert!(parsed.auto_parry);
        assert!(parsed.auto_dodge);
        assert_eq!(parsed.perfect_window_pct, 45);
        assert_eq!(parsed.counter_action_id, 0x6C);
        assert_eq!(parsed.dodge_action_id, 0x6E);
        assert_eq!(parsed.toggle_vk, 0x24);
        assert!(parsed.enable_overlay);
    }
}
