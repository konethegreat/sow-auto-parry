use parking_lot::Mutex;
use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_RING_ENTRIES: usize = 256;

struct LoggerState {
    ring: VecDeque<String>,
    file: Option<File>,
}

static LOGGER: OnceLock<Mutex<LoggerState>> = OnceLock::new();

fn state() -> &'static Mutex<LoggerState> {
    LOGGER.get_or_init(|| {
        Mutex::new(LoggerState {
            ring: VecDeque::with_capacity(MAX_RING_ENTRIES),
            file: None,
        })
    })
}

pub fn init_file(path: PathBuf) {
    let mut guard = state().lock();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    guard.file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(path)
        .ok();
}

pub fn record(level: &str, module: &str, message: &str) {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() % 86_400)
        .unwrap_or(0);
    let hh = secs / 3600;
    let mm = (secs % 3600) / 60;
    let ss = secs % 60;
    let line = format!("[{hh:02}:{mm:02}:{ss:02}][{level}][{module}] {message}");

    let mut guard = state().lock();
    if let Some(file) = guard.file.as_mut() {
        let _ = writeln!(file, "{line}");
        let _ = file.flush();
    }
    if guard.ring.len() >= MAX_RING_ENTRIES {
        guard.ring.pop_front();
    }
    guard.ring.push_back(line);
}

pub fn info(module: &str, message: impl AsRef<str>) {
    record("INFO", module, message.as_ref());
}

pub fn warn(module: &str, message: impl AsRef<str>) {
    record("WARN", module, message.as_ref());
}

pub fn error(module: &str, message: impl AsRef<str>) {
    record("ERROR", module, message.as_ref());
}

pub fn recent_lines() -> Vec<String> {
    state().lock().ring.iter().cloned().collect()
}
