pub mod combat_assist;
pub mod config;
pub mod core;
pub mod overlay;
pub mod runtime;
pub mod signatures;

use crate::core::log;
use crate::overlay::AutoParryOverlay;
use crate::runtime::ModRuntime;
use hudhook::hooks::dx11::ImguiDx11Hooks;
use parking_lot::Mutex;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::Arc;
use windows_sys::Win32::System::SystemServices::DLL_PROCESS_ATTACH;

struct HudhookLogBridge;
struct BridgeVisitor(String);

impl hudhook::tracing::field::Visit for BridgeVisitor {
    fn record_debug(
        &mut self,
        field: &hudhook::tracing::field::Field,
        value: &dyn std::fmt::Debug,
    ) {
        use std::fmt::Write;
        if !self.0.is_empty() {
            self.0.push(' ');
        }
        let _ = write!(self.0, "{}={:?}", field.name(), value);
    }
}

impl hudhook::tracing::Subscriber for HudhookLogBridge {
    fn enabled(&self, metadata: &hudhook::tracing::Metadata<'_>) -> bool {
        *metadata.level() <= hudhook::tracing::Level::WARN
    }

    fn new_span(
        &self,
        _span: &hudhook::tracing::span::Attributes<'_>,
    ) -> hudhook::tracing::span::Id {
        hudhook::tracing::span::Id::from_u64(1)
    }

    fn record(
        &self,
        _span: &hudhook::tracing::span::Id,
        _values: &hudhook::tracing::span::Record<'_>,
    ) {
    }

    fn record_follows_from(
        &self,
        _span: &hudhook::tracing::span::Id,
        _follows: &hudhook::tracing::span::Id,
    ) {
    }

    fn event(&self, event: &hudhook::tracing::Event<'_>) {
        let mut visitor = BridgeVisitor(String::new());
        event.record(&mut visitor);
        let level = match *event.metadata().level() {
            hudhook::tracing::Level::ERROR => "ERROR",
            hudhook::tracing::Level::WARN => "WARN",
            hudhook::tracing::Level::INFO => "INFO",
            hudhook::tracing::Level::DEBUG => "DEBUG",
            hudhook::tracing::Level::TRACE => "TRACE",
        };
        log::record(level, "hudhook", &visitor.0);
    }

    fn enter(&self, _span: &hudhook::tracing::span::Id) {}
    fn exit(&self, _span: &hudhook::tracing::span::Id) {}
}

#[unsafe(no_mangle)]
pub extern "system" fn DllMain(
    hmodule: isize,
    ul_reason_for_call: u32,
    _lp_reserved: *mut c_void,
) -> i32 {
    if ul_reason_for_call == DLL_PROCESS_ATTACH {
        std::thread::spawn(move || {
            bootstrap(hmodule);
        });
    }
    1
}

fn bootstrap(hmodule: isize) {
    log::init_file(PathBuf::from("plugins").join("sow_auto_parry.log"));
    log::info("Core", "sow_auto_parry.dll v1.1.0 attached");
    let _ = hudhook::tracing::subscriber::set_global_default(HudhookLogBridge);

    let runtime = Arc::new(Mutex::new(ModRuntime::initialize()));
    let enable_overlay = runtime.lock().config.enable_overlay;

    if enable_overlay {
        let overlay = AutoParryOverlay::new(Arc::clone(&runtime));
        if let Err(err) = hudhook::Hudhook::builder()
            .with::<ImguiDx11Hooks>(overlay)
            .with_hmodule(hudhook::windows::Win32::Foundation::HINSTANCE(hmodule as *mut c_void))
            .build()
            .apply()
        {
            log::error("UI", format!("DX11 overlay hook failed (mod still active headless): {err:?}"));
            // Keep runtime alive even if DX11 overlay failed to attach.
            std::mem::forget(runtime);
        }
    } else {
        log::info("Core", "Running headless (enable_overlay = false in sow_auto_parry.toml)");
        std::mem::forget(runtime);
    }
}
