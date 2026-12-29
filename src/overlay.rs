use crate::config::AssistMode;
use crate::core::log;
use crate::runtime::ModRuntime;
use hudhook::imgui::{Condition, ConfigFlags, Context, StyleColor, Ui};
use hudhook::{ImguiRenderLoop, MessageFilter, RenderContext};
use parking_lot::Mutex;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_F11,
};
use windows_sys::Win32::UI::WindowsAndMessaging::ClipCursor;

fn action_label(id: u32) -> &'static str {
    match id {
        0x6C | 0x85 | 0x68 => "Triangle / Y / RMB (Counter)",
        0x6E | 0x69 | 0x0C => "Cross / A / Space (Dodge)",
        0x6B | 0x67 => "Square / X (Attack)",
        0x6D | 0x6A => "Circle / B (Stun)",
        _ => "custom id",
    }
}

fn apply_theme(ctx: &mut Context) {
    let style = ctx.style_mut();
    style.window_rounding = 6.0;
    style.frame_rounding = 4.0;
    style.grab_rounding = 4.0;
    style.window_border_size = 1.0;
    style.frame_padding = [8.0, 5.0];
    style.item_spacing = [8.0, 6.0];

    let c = &mut style.colors;
    c[StyleColor::WindowBg as usize] = [0.07, 0.08, 0.10, 0.94];
    c[StyleColor::TitleBg as usize] = [0.05, 0.07, 0.09, 1.0];
    c[StyleColor::TitleBgActive as usize] = [0.08, 0.24, 0.30, 1.0];
    c[StyleColor::Border as usize] = [0.18, 0.56, 0.68, 0.55];
    c[StyleColor::FrameBg as usize] = [0.12, 0.14, 0.18, 1.0];
    c[StyleColor::FrameBgHovered as usize] = [0.16, 0.32, 0.39, 1.0];
    c[StyleColor::FrameBgActive as usize] = [0.20, 0.45, 0.54, 1.0];
    c[StyleColor::CheckMark as usize] = [0.35, 0.92, 0.96, 1.0];
    c[StyleColor::SliderGrab as usize] = [0.24, 0.72, 0.84, 1.0];
    c[StyleColor::SliderGrabActive as usize] = [0.35, 0.92, 0.96, 1.0];
    c[StyleColor::Button as usize] = [0.12, 0.28, 0.34, 1.0];
    c[StyleColor::ButtonHovered as usize] = [0.18, 0.44, 0.54, 1.0];
    c[StyleColor::ButtonActive as usize] = [0.24, 0.58, 0.70, 1.0];
    c[StyleColor::Header as usize] = [0.14, 0.32, 0.40, 0.85];
    c[StyleColor::HeaderHovered as usize] = [0.18, 0.46, 0.56, 0.95];
    c[StyleColor::HeaderActive as usize] = [0.22, 0.56, 0.68, 1.0];
}

pub struct AutoParryOverlay {
    runtime: Arc<Mutex<ModRuntime>>,
    visible: AtomicBool,
    learning_passthrough: AtomicBool,
    toggle_vk: i32,
    eject_vk: i32,
    toggle_was_down: bool,
    alt_toggle_was_down: bool,
    eject_was_down: bool,
    show_advanced: bool,
}

impl AutoParryOverlay {
    pub fn new(runtime: Arc<Mutex<ModRuntime>>) -> Self {
        let (toggle_vk, eject_vk) = {
            let rt = runtime.lock();
            (rt.config.toggle_vk as i32, rt.config.eject_vk as i32)
        };
        Self {
            runtime,
            visible: AtomicBool::new(false),
            learning_passthrough: AtomicBool::new(false),
            toggle_vk,
            eject_vk,
            toggle_was_down: false,
            alt_toggle_was_down: false,
            eject_was_down: false,
            show_advanced: false,
        }
    }

    fn set_visible(&self, next: bool) {
        self.visible.store(next, Ordering::Relaxed);
        log::info(
            "UI",
            if next {
                "Menu shown (HOME / F11)"
            } else {
                "Menu hidden (HOME / F11)"
            },
        );
        if next {
            unsafe {
                let _ = ClipCursor(std::ptr::null());
            }
        }
    }

    fn eject_now(&mut self) {
        self.runtime.lock().disable_all();
        log::info("Core", "Unload requested: all hooks restored");
        hudhook::eject();
    }

    fn poll_hotkeys(&mut self) {
        let mut toggled = false;
        let toggle_down = unsafe { (GetAsyncKeyState(self.toggle_vk) as u16 & 0x8000) != 0 };
        if toggle_down && !self.toggle_was_down {
            toggled = true;
        }
        self.toggle_was_down = toggle_down;

        let f11_down = unsafe { (GetAsyncKeyState(VK_F11 as i32) as u16 & 0x8000) != 0 };
        if f11_down && !self.alt_toggle_was_down {
            toggled = true;
        }
        self.alt_toggle_was_down = f11_down;

        if toggled {
            let next = !self.visible.load(Ordering::Relaxed);
            self.set_visible(next);
        }

        let ctrl_down = unsafe { (GetAsyncKeyState(VK_CONTROL as i32) as u16 & 0x8000) != 0 };
        let eject_down =
            ctrl_down && unsafe { (GetAsyncKeyState(self.eject_vk) as u16 & 0x8000) != 0 };
        if eject_down && !self.eject_was_down {
            self.eject_now();
        }
        self.eject_was_down = eject_down;
    }
}

impl ImguiRenderLoop for AutoParryOverlay {
    fn initialize<'a>(&'a mut self, ctx: &mut Context, _render_context: &'a mut dyn RenderContext) {
        apply_theme(ctx);
        let io = ctx.io_mut();
        io.mouse_draw_cursor = true;
        io.config_flags.insert(ConfigFlags::NAV_ENABLE_KEYBOARD);
        log::info(
            "UI",
            "Overlay ready. Press HOME or F11 to toggle menu, CTRL+END to unload.",
        );
    }

    fn before_render<'a>(
        &'a mut self,
        ctx: &mut Context,
        _render_context: &'a mut dyn RenderContext,
    ) {
        ctx.io_mut().mouse_draw_cursor = self.visible.load(Ordering::Relaxed);
    }

    fn render(&mut self, ui: &mut Ui) {
        static RENDER_FRAMES: AtomicUsize = AtomicUsize::new(0);
        let frame = RENDER_FRAMES.fetch_add(1, Ordering::Relaxed) + 1;
        if frame == 2 {
            log::info("UI", "Present hook active");
        }

        self.poll_hotkeys();
        if !self.visible.load(Ordering::Relaxed) {
            return;
        }

        let mut rt = self.runtime.lock();
        self.learning_passthrough
            .store(rt.engine.is_learning(), Ordering::Relaxed);
        let mut keep_open = true;
        let mut dirty = false;
        let mut request_eject = false;

        ui.window("Auto Perfect Parry & Auto Dodge v1.1.0")
            .opened(&mut keep_open)
            .size([470.0, 460.0], Condition::FirstUseEver)
            .build(|| {
                if !rt.available {
                    ui.text_colored(
                        [0.95, 0.35, 0.35, 1.0],
                        "Signatures unresolved for this executable build. Check plugins\\sow_auto_parry.log.",
                    );
                    ui.separator();
                }

                if ui.checkbox("Auto Perfect Parry (Fatal Counter)", &mut rt.config.auto_parry) {
                    dirty = true;
                }
                ui.same_line();
                if ui.checkbox("Auto Dodge (Unblockable)", &mut rt.config.auto_dodge) {
                    dirty = true;
                }

                ui.separator();

                ui.text("Counter Mode:");
                ui.same_line();
                if ui.radio_button("Full Auto##p", &mut rt.config.parry_mode, AssistMode::FullAuto) {
                    dirty = true;
                }
                ui.same_line();
                if ui.radio_button("Assist Only##p", &mut rt.config.parry_mode, AssistMode::AssistOnly) {
                    dirty = true;
                }
                ui.same_line();
                if ui.radio_button("Off##p", &mut rt.config.parry_mode, AssistMode::Off) {
                    dirty = true;
                }

                ui.text("Dodge Mode:  ");
                ui.same_line();
                if ui.radio_button("Full Auto##d", &mut rt.config.dodge_mode, AssistMode::FullAuto) {
                    dirty = true;
                }
                ui.same_line();
                if ui.radio_button("Assist Only##d", &mut rt.config.dodge_mode, AssistMode::AssistOnly) {
                    dirty = true;
                }
                ui.same_line();
                if ui.radio_button("Off##d", &mut rt.config.dodge_mode, AssistMode::Off) {
                    dirty = true;
                }

                ui.separator();

                let mut pct = rt.config.perfect_window_pct as i32;
                if ui.slider("Counter Timing (% of window)", 10, 85, &mut pct) {
                    rt.config.perfect_window_pct = pct.clamp(10, 85) as u32;
                    dirty = true;
                }
                ui.text_disabled("Default 45% hits Fatal / Perfect Counter reliably. Lower = earlier.");

                let mut delay = rt.config.reaction_delay_ms as i32;
                if ui.slider("Extra Delay (ms)", 0, 150, &mut delay) {
                    rt.config.reaction_delay_ms = delay.max(0) as u32;
                    dirty = true;
                }

                ui.separator();

                if ui.button("Save Settings") {
                    rt.save_config();
                }
                ui.same_line();
                if ui.button("Test Counter") {
                    match rt.engine.test_parry_input() {
                        Ok(()) => rt.status_banner = "Test Counter dispatched".to_string(),
                        Err(e) => rt.status_banner = format!("Test failed: {e}"),
                    }
                }
                ui.same_line();
                if ui.button("Test Dodge") {
                    match rt.engine.test_dodge_input() {
                        Ok(()) => rt.status_banner = "Test Dodge dispatched".to_string(),
                        Err(e) => rt.status_banner = format!("Test failed: {e}"),
                    }
                }
                ui.same_line();
                if ui.button("Unload DLL") {
                    request_eject = true;
                }

                ui.separator();
                ui.text_colored(
                    [0.45, 0.88, 0.68, 1.0],
                    format!(
                        "Prompts: {} | Parries: {} | Dodges: {} | Hits: {} | LastInput: 0x{:X}",
                        rt.engine.prompt_events(),
                        rt.engine.total_parries(),
                        rt.engine.total_dodges(),
                        rt.engine.matched_press_hits(),
                        rt.engine.last_real_action(),
                    ),
                );

                ui.separator();
                ui.checkbox("Advanced / Custom Keybind Remapping", &mut self.show_advanced);
                if self.show_advanced {
                    let mut counter = rt.config.counter_action_id as i32;
                    if ui.input_int("Counter Action ID", &mut counter).build() {
                        rt.config.counter_action_id = counter.clamp(1, 0x178) as u32;
                        dirty = true;
                    }
                    ui.same_line();
                    ui.text_disabled(format!(
                        "0x{:X} ({})",
                        rt.config.counter_action_id,
                        action_label(rt.config.counter_action_id)
                    ));

                    let mut dodge = rt.config.dodge_action_id as i32;
                    if ui.input_int("Dodge Action ID", &mut dodge).build() {
                        rt.config.dodge_action_id = dodge.clamp(1, 0x178) as u32;
                        dirty = true;
                    }
                    ui.same_line();
                    ui.text_disabled(format!(
                        "0x{:X} ({})",
                        rt.config.dodge_action_id,
                        action_label(rt.config.dodge_action_id)
                    ));

                    if ui.checkbox("Swap Counter / Dodge Prompt Kinds", &mut rt.config.swap_prompt_kind) {
                        dirty = true;
                    }

                    if ui.button("Learn Counter (4s)") {
                        match rt.engine.begin_learn(1) {
                            Ok(()) => {
                                self.learning_passthrough.store(true, Ordering::Relaxed);
                                rt.status_banner = "Press your Counter button/key now (4s)".to_string();
                            }
                            Err(e) => rt.status_banner = format!("Learn failed: {e}"),
                        }
                    }
                    ui.same_line();
                    if ui.button("Learn Dodge (4s)") {
                        match rt.engine.begin_learn(2) {
                            Ok(()) => {
                                self.learning_passthrough.store(true, Ordering::Relaxed);
                                rt.status_banner = "Press your Dodge button/key now (4s)".to_string();
                            }
                            Err(e) => rt.status_banner = format!("Learn failed: {e}"),
                        }
                    }

                    if rt.engine.is_learning() {
                        ui.text_colored([0.95, 0.78, 0.25, 1.0], "Listening: tap your button now...");
                    } else {
                        let candidates = rt.engine.learn_candidates();
                        if !candidates.is_empty() {
                            ui.text("Detected button IDs:");
                            for id in candidates {
                                if ui.small_button(format!("Set Counter 0x{id:X}##c{id:X}")) {
                                    rt.config.counter_action_id = id;
                                    dirty = true;
                                }
                                ui.same_line();
                                if ui.small_button(format!("Set Dodge 0x{id:X}##d{id:X}")) {
                                    rt.config.dodge_action_id = id;
                                    dirty = true;
                                }
                            }
                        }
                    }
                }

                ui.separator();
                ui.text_disabled(format!(
                    "HOME / F11: Toggle | CTRL+END: Unload | {}",
                    rt.status_banner
                ));
            });

        if dirty {
            rt.apply_config();
        }
        drop(rt);

        if request_eject {
            self.eject_now();
            return;
        }
        if !keep_open {
            self.set_visible(false);
        }
    }

    fn message_filter(&self, _io: &hudhook::imgui::Io) -> MessageFilter {
        if self.visible.load(Ordering::Relaxed) && !self.learning_passthrough.load(Ordering::Relaxed)
        {
            MessageFilter::InputKeyboard | MessageFilter::InputMouse
        } else {
            MessageFilter::empty()
        }
    }
}
