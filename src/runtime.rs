use crate::combat_assist::CombatAssistEngine;
use crate::config::{AssistMode, ModConfig};
use crate::core::log;
use crate::core::memory;
use crate::core::patch::warm_cave_slab;
use crate::core::scanner::ModuleRegion;
use crate::signatures::find_spec;
use std::path::PathBuf;
use std::sync::atomic::Ordering;

pub struct ModRuntime {
    pub config: ModConfig,
    pub config_path: PathBuf,
    pub engine: CombatAssistEngine,
    pub status_banner: String,
    pub available: bool,
}

impl ModRuntime {
    pub fn initialize() -> Self {
        let config_path = ModConfig::default_path();
        let config = ModConfig::load_or_create(&config_path);
        let region = ModuleRegion::main_executable().ok();

        if let Some(r) = region {
            log::info(
                "Core",
                format!("Attached to host image base=0x{:X}, size=0x{:X}", r.base, r.size),
            );
            match warm_cave_slab(r.base + 0x10_0000) {
                Ok(slab) => log::info("Core", format!("Allocated near code-cave slab at 0x{slab:X}")),
                Err(err) => log::warn("Core", format!("Near cave slab fallback: {err}")),
            }
        } else {
            log::warn("Core", "Could not resolve host main module region");
        }

        let resolve = |id: &str| -> Option<usize> {
            let r = region?;
            let spec = find_spec(id)?;
            let m = unsafe { r.scan_unique(spec.pattern).ok()? };
            Some(m + spec.patch_offset)
        };

        let parry_target = resolve("parry_window_open_hook");
        let prompt_target = resolve("counter_prompt_hook");
        let down_target = resolve("combat_input_down");

        // Resolve FireActionPressed and FireActionReleased dynamically from the
        // displacement-free input dispatch callback so Steam, GOG, and other builds all work.
        let dispatch_site = resolve("input_dispatch_callback");
        let resolve_rel32_call = |call_addr: usize| -> Option<usize> {
            let opcode = memory::try_read::<u8>(call_addr)?;
            if opcode != 0xE8 {
                return None;
            }
            let disp = memory::try_read::<i32>(call_addr + 1)?;
            Some((call_addr as isize + 5 + disp as isize) as usize)
        };
        let fire_pressed_target = dispatch_site.and_then(|m| resolve_rel32_call(m + 12));
        let fire_released_target = dispatch_site.and_then(|m| resolve_rel32_call(m + 40));

        let global_a = (|| {
            let r = region?;
            let spec = find_spec("get_local_player")?;
            let m = unsafe { r.scan_unique(spec.pattern).ok()? };
            let disp = memory::try_read::<i32>(m + 3)?;
            Some((m as isize + 7 + disp as isize) as usize)
        })()
        .unwrap_or(0);

        let global_b = (|| {
            let r = region?;
            let spec = find_spec("counter_prompt_hook")?;
            let m = unsafe { r.scan_unique(spec.pattern).ok()? };
            let disp = memory::try_read::<i32>(m + 3)?;
            Some((m as isize + 7 + disp as isize) as usize)
        })()
        .unwrap_or(0);

        let engine = CombatAssistEngine::new(
            parry_target,
            prompt_target,
            down_target,
            fire_pressed_target,
            fire_released_target,
            global_a,
            global_b,
        );
        let available = engine.is_available();

        let status_banner = if available {
            log::info(
                "Core",
                format!(
                    "All hooks resolved: Prompt=0x{:X}, IsActionDown=0x{:X}, FirePressed=0x{:X}, FireReleased=0x{:X}",
                    prompt_target.unwrap_or(0),
                    down_target.unwrap_or(0),
                    fire_pressed_target.unwrap_or(0),
                    fire_released_target.unwrap_or(0),
                ),
            );
            "Ready (Hooks active)".to_string()
        } else {
            log::error("Core", "One or more AOB signatures did not resolve (game version mismatch?)");
            "Error: AOB signatures unresolved".to_string()
        };

        let mut rt = Self {
            config,
            config_path,
            engine,
            status_banner,
            available,
        };
        rt.apply_config();
        rt
    }

    pub fn apply_config(&mut self) {
        let cfg = &self.config;
        self.engine
            .control
            .auto_parry_enabled
            .store(cfg.auto_parry, Ordering::Relaxed);
        self.engine
            .control
            .auto_dodge_enabled
            .store(cfg.auto_dodge, Ordering::Relaxed);
        self.engine
            .control
            .perfect_window_pct
            .store(cfg.perfect_window_pct.min(90), Ordering::Relaxed);
        self.engine
            .control
            .reaction_delay_ms
            .store(cfg.reaction_delay_ms, Ordering::Relaxed);
        self.engine.sync_control_from_flags(
            cfg.counter_action_id,
            cfg.dodge_action_id,
            cfg.swap_prompt_kind,
            cfg.parry_mode == AssistMode::Off,
            cfg.parry_mode == AssistMode::AssistOnly,
            cfg.dodge_mode == AssistMode::Off,
            cfg.dodge_mode == AssistMode::AssistOnly,
        );
        if self.available {
            if let Err(err) = self.engine.sync_hook() {
                log::error("Core", format!("Failed to sync hooks: {err}"));
                self.status_banner = format!("Hook error: {err}");
            }
        }
    }

    pub fn save_config(&mut self) {
        match self.config.save(&self.config_path) {
            Ok(()) => {
                self.status_banner = format!("Saved {}", self.config_path.display());
                log::info("Config", self.status_banner.clone());
            }
            Err(err) => {
                self.status_banner = format!("Save failed: {err}");
                log::error("Config", self.status_banner.clone());
            }
        }
    }

    pub fn disable_all(&mut self) {
        self.config.auto_parry = false;
        self.config.auto_dodge = false;
        self.apply_config();
    }
}
