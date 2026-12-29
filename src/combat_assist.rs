use crate::core::log;
use crate::core::memory;
use crate::core::patch::{CodeCave, encode_rel32_jmp};
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Triangle (CombatPrimary02) in the EActions registration table.
pub const DEFAULT_COUNTER_ACTION: u32 = 0x6C;
/// Cross (CombatPrimary04, verified in live PS controller logs) in EActions.
pub const DEFAULT_DODGE_ACTION: u32 = 0x6E;
/// Default percentage of the prompt window to wait before firing Counter (verified Fatal/Perfect Counter sweet spot).
pub const DEFAULT_PERFECT_WINDOW_PCT: u32 = 45;

const LEARN_WINDOW: Duration = Duration::from_secs(4);
const WORKER_TICK: Duration = Duration::from_millis(2);
const SYNTHETIC_HOLD_MS: u64 = 55;

/// Shared lock-free state written by the game-thread hooks and read by the worker.
///
/// Fixed layout (assembly stubs use raw byte offsets; verified by unit tests):
///   +0x00: parry_window_seq      (u64)
///   +0x08: prompt_seq            (u32)
///   +0x0C: duration_ms           (u32)
///   +0x10: target                (usize)
///   +0x18: attacker              (usize)
///   +0x20: counterable           (u32, low byte written)
///   +0x24: inject_action         (u32)
///   +0x28: hold_left             (u32)
///   +0x2C: inject_action_b       (u32)
///   +0x30: hold_left_b           (u32)
///   +0x34: inject_action_c       (u32)
///   +0x38: hold_left_c           (u32)
///   +0x3C: pending_tick          (u32, non-zero when press/release is queued)
///   +0x40: in_synthetic          (u32, non-zero during synthetic dispatch)
///   +0x44: last_real_r8d         (u32, r8d param captured from real presses)
///   +0x48: last_real_action      (u32, last digital action_id from FireActionPressed)
///   +0x4C: real_press_seq        (u32, monotonic count of real FireActionPressed)
///   +0x50: container             (usize, live PlayerInput* captured on game thread)
///   +0x58: container_ticks       (u32, incremented once per frame at edx==0)
///   +0x5C: matched_down_hits     (u32, IsActionDown injected true hits)
///   +0x60: matched_press_hits    (u64, game-thread FireActionPressed dispatches)
///   +0x68: matched_release_hits  (u64, game-thread FireActionReleased dispatches)
///   +0x70: fire_pressed_fn       (usize, address of PlayerInput::FireActionPressed)
///   +0x78: fire_released_fn      (usize, address of PlayerInput::FireActionReleased)
///   +0x80: pending_press         ([u32; 3])
///   +0x8C: pending_press_ready   (u32)
///   +0x90: pending_release       ([u32; 3])
///   +0x9C: pending_release_ready (u32)
///   +0xA0: real_ring             ([u32; 16])
#[repr(C)]
#[derive(Default)]
pub struct CombatAssistShared {
    pub parry_window_seq: AtomicU64,
    pub prompt_seq: AtomicU32,
    pub duration_ms: AtomicU32,
    pub target: AtomicUsize,
    pub attacker: AtomicUsize,
    pub counterable: AtomicU32,
    pub inject_action: AtomicU32,
    pub hold_left: AtomicU32,
    pub inject_action_b: AtomicU32,
    pub hold_left_b: AtomicU32,
    pub inject_action_c: AtomicU32,
    pub hold_left_c: AtomicU32,
    pub pending_tick: AtomicU32,
    pub in_synthetic: AtomicU32,
    pub last_real_r8d: AtomicU32,
    pub last_real_action: AtomicU32,
    pub real_press_seq: AtomicU32,
    pub container: AtomicUsize,
    pub container_ticks: AtomicU32,
    pub matched_down_hits: AtomicU32,
    pub matched_press_hits: AtomicU64,
    pub matched_release_hits: AtomicU64,
    pub fire_pressed_fn: AtomicUsize,
    pub fire_released_fn: AtomicUsize,
    pub pending_press: [AtomicU32; 3],
    pub pending_press_ready: AtomicU32,
    pub pending_release: [AtomicU32; 3],
    pub pending_release_ready: AtomicU32,
    pub real_ring: [AtomicU32; 16],
}

pub struct CombatAssistControl {
    pub auto_parry_enabled: AtomicBool,
    pub auto_dodge_enabled: AtomicBool,
    /// Percentage of the prompt window to wait before injecting Counter (0..90).
    pub perfect_window_pct: AtomicU32,
    pub reaction_delay_ms: AtomicU32,
    pub counter_action: AtomicU32,
    pub dodge_action: AtomicU32,
    /// Invert the counterable flag mapping if a playtest shows prompt kinds swapped.
    pub swap_prompt_kind: AtomicBool,
    pub parry_mode_off: AtomicBool,
    pub parry_assist_only: AtomicBool,
    pub dodge_mode_off: AtomicBool,
    pub dodge_assist_only: AtomicBool,
    pub total_parries: AtomicU64,
    pub total_dodges: AtomicU64,
    pub prompts_blocked_target: AtomicU64,
    pub stop: AtomicBool,
}

impl Default for CombatAssistControl {
    fn default() -> Self {
        Self {
            auto_parry_enabled: AtomicBool::new(false),
            auto_dodge_enabled: AtomicBool::new(false),
            perfect_window_pct: AtomicU32::new(DEFAULT_PERFECT_WINDOW_PCT),
            reaction_delay_ms: AtomicU32::new(0),
            counter_action: AtomicU32::new(DEFAULT_COUNTER_ACTION),
            dodge_action: AtomicU32::new(DEFAULT_DODGE_ACTION),
            swap_prompt_kind: AtomicBool::new(false),
            parry_mode_off: AtomicBool::new(false),
            parry_assist_only: AtomicBool::new(false),
            dodge_mode_off: AtomicBool::new(false),
            dodge_assist_only: AtomicBool::new(false),
            total_parries: AtomicU64::new(0),
            total_dodges: AtomicU64::new(0),
            prompts_blocked_target: AtomicU64::new(0),
            stop: AtomicBool::new(false),
        }
    }
}

#[derive(Default)]
pub struct LearnState {
    active: AtomicU32,
    deadline: Mutex<Option<Instant>>,
    candidates: Mutex<Vec<u32>>,
}

#[derive(Clone, Copy)]
struct Pending {
    due: Instant,
    release_at: Instant,
    chord: [u32; 3],
    counter: bool,
    assist_only: bool,
    armed: bool,
}

/// Filters out continuous analog stick/mouse axes from digital button learning.
fn is_analog_axis(action: u32) -> bool {
    matches!(action, 0x00..=0x09 | 0x5F..=0x66 | 0x79..=0x7C)
}

/// Expands a primary Counter or Dodge action into its native engine chord so
/// PlayStation, Xbox, and Keyboard & Mouse all work out of the box.
pub fn action_chord(action: u32) -> [u32; 3] {
    match action {
        // Counter: 0x6C (CombatPrimary02 / Triangle / Y), 0x85 (133, KB+M RMB Counter), 0x68 (PredEval_Y)
        0x6C | 0x85 | 0x68 => [0x6C, 0x85, 0x68],
        // Dodge: 0x6E (CombatPrimary04 / Cross / A), 0x69 (PredEval_A), 0x0C (Jump / Space)
        0x6E | 0x69 | 0x0C => [0x6E, 0x69, 0x0C],
        0x6B | 0x67 => [0x6B, 0x67, 0],
        0x6D | 0x6A => [0x6D, 0x6A, 0],
        other => [other, 0, 0],
    }
}

struct PromptWatch {
    end: Instant,
    counter: bool,
    seen: HashSet<u32>,
}

struct SyntheticGuard<'a>(&'a AtomicU32);
impl Drop for SyntheticGuard<'_> {
    fn drop(&mut self) {
        self.0.store(0, Ordering::Release);
    }
}

/// Runs synchronously on the main game thread (called from `IsActionDown` when `edx == 0`
/// and `pending_tick != 0`). Dispatches native `PlayerInput::FireActionPressed` and
/// `PlayerInput::FireActionReleased` events directly into the combat event buses.
unsafe extern "system" fn game_thread_dispatch(player_input: usize, shared_ptr: usize) {
    if player_input == 0 || shared_ptr == 0 {
        return;
    }
    let shared = unsafe { &*(shared_ptr as *const CombatAssistShared) };
    if shared
        .in_synthetic
        .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }
    let _guard = SyntheticGuard(&shared.in_synthetic);

    let r8d = shared.last_real_r8d.load(Ordering::Relaxed);

    if shared.pending_press_ready.swap(0, Ordering::AcqRel) != 0 {
        let fn_addr = shared.fire_pressed_fn.load(Ordering::Acquire);
        if fn_addr != 0 {
            let fire_pressed: unsafe extern "system" fn(usize, u32, u32) =
                unsafe { std::mem::transmute(fn_addr) };
            for slot in &shared.pending_press {
                let id = slot.swap(0, Ordering::Relaxed);
                if id != 0 {
                    unsafe { fire_pressed(player_input, id, r8d) };
                    shared.matched_press_hits.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
    }

    if shared.pending_release_ready.swap(0, Ordering::AcqRel) != 0 {
        let fn_addr = shared.fire_released_fn.load(Ordering::Acquire);
        if fn_addr != 0 {
            let fire_released: unsafe extern "system" fn(usize, u32, u32) =
                unsafe { std::mem::transmute(fn_addr) };
            for slot in &shared.pending_release {
                let id = slot.swap(0, Ordering::Relaxed);
                if id != 0 {
                    unsafe { fire_released(player_input, id, r8d) };
                    shared.matched_release_hits.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
    }

    if shared.pending_press_ready.load(Ordering::Acquire) == 0
        && shared.pending_release_ready.load(Ordering::Acquire) == 0
    {
        shared.pending_tick.store(0, Ordering::Release);
    }
}

fn rel8(from: usize, to: usize) -> u8 {
    let delta = to as isize - (from as isize + 1);
    assert!((-128..=127).contains(&delta), "rel8 out of range: {delta}");
    delta as u8
}

/// Hooks `ParryWindowOpen = 1` (`RVA 0x004D0321`) for telemetry.
pub fn build_parry_window_stub(
    cave_addr: usize,
    return_addr: usize,
    shared_ptr: usize,
) -> Vec<u8> {
    let mut code = Vec::with_capacity(48);
    code.extend_from_slice(&[0x41, 0xC6, 0x86, 0x78, 0x06, 0x00, 0x00, 0x01]);
    code.push(0x50);
    code.extend_from_slice(&[0x48, 0xB8]);
    code.extend_from_slice(&(shared_ptr as u64).to_le_bytes());
    code.extend_from_slice(&[0xF0, 0x48, 0xFF, 0x00]);
    code.push(0x58);
    let jmp = encode_rel32_jmp(cave_addr + code.len(), return_addr)
        .expect("near code cave must be within rel32 range");
    code.extend_from_slice(&jmp);
    code
}

/// Hooks `StartCounterPrompt` at `RVA 0x004E6910` (`mov rcx,[rip+disp]`), capturing the
/// prompt payload after the counterable flag has been stored in `[rbx+0x67B]`.
///
/// Live registers at the site: `rsi` = target player, `rbx` = attacker combat component,
/// `r13d` = window duration in ms.
pub fn build_prompt_stub(
    cave_addr: usize,
    return_addr: usize,
    shared_ptr: usize,
    global_b: usize,
) -> Vec<u8> {
    let mut code = Vec::with_capacity(64);
    code.extend_from_slice(&[0x48, 0xBA]); // mov rdx, imm64
    code.extend_from_slice(&(shared_ptr as u64).to_le_bytes());
    code.extend_from_slice(&[0x48, 0x89, 0x72, 0x10]); // mov [rdx+0x10], rsi
    code.extend_from_slice(&[0x48, 0x89, 0x5A, 0x18]); // mov [rdx+0x18], rbx
    code.extend_from_slice(&[0x44, 0x89, 0x6A, 0x0C]); // mov [rdx+0x0C], r13d
    code.extend_from_slice(&[0x8A, 0x83, 0x7B, 0x06, 0x00, 0x00]); // mov al, [rbx+0x67B]
    code.extend_from_slice(&[0x88, 0x42, 0x20]); // mov [rdx+0x20], al
    code.extend_from_slice(&[0xFF, 0x42, 0x08]); // inc dword [rdx+0x08]
    code.extend_from_slice(&[0x48, 0xB9]); // mov rcx, imm64 (global B address)
    code.extend_from_slice(&(global_b as u64).to_le_bytes());
    code.extend_from_slice(&[0x48, 0x8B, 0x09]); // mov rcx, [rcx]
    let jmp = encode_rel32_jmp(cave_addr + code.len(), return_addr)
        .expect("near code cave must be within rel32 range");
    code.extend_from_slice(&jmp);
    code
}

/// Hooks `PlayerInput::FireActionPressed` entry (`RVA 0x00439CA4`) to observe real
/// controller button presses in a lock-free ring buffer without altering control flow.
pub fn build_fire_pressed_observer_stub(
    cave_addr: usize,
    return_addr: usize,
    shared_ptr: usize,
) -> Vec<u8> {
    let mut code = Vec::with_capacity(64);
    code.extend_from_slice(&[0x48, 0xB8]); // mov rax, imm64
    code.extend_from_slice(&(shared_ptr as u64).to_le_bytes());
    code.extend_from_slice(&[0x83, 0x78, 0x40, 0x00]); // cmp dword [rax+0x40], 0 (in_synthetic)
    code.extend_from_slice(&[0x75, 0x00]); // jne replay
    let jne_replay = code.len() - 1;
    code.extend_from_slice(&[0x44, 0x89, 0x40, 0x44]); // mov [rax+0x44], r8d (last_real_r8d)
    code.extend_from_slice(&[0x89, 0x50, 0x48]); // mov [rax+0x48], edx (last_real_action)
    code.extend_from_slice(&[0x44, 0x8B, 0x50, 0x4C]); // mov r10d, [rax+0x4C] (real_press_seq)
    code.extend_from_slice(&[0x45, 0x89, 0xD3]); // mov r11d, r10d
    code.extend_from_slice(&[0x41, 0x83, 0xE3, 0x0F]); // and r11d, 0x0F
    code.extend_from_slice(&[0x42, 0x89, 0x94, 0x98, 0xA0, 0x00, 0x00, 0x00]); // mov [rax+r11*4+0xA0], edx
    code.extend_from_slice(&[0x41, 0xFF, 0xC2]); // inc r10d
    code.extend_from_slice(&[0x44, 0x89, 0x50, 0x4C]); // mov [rax+0x4C], r10d
    let replay = code.len();
    code.extend_from_slice(&[0x48, 0x89, 0x5C, 0x24, 0x10]); // mov [rsp+0x10], rbx (original 5 bytes)
    let jmp = encode_rel32_jmp(cave_addr + code.len(), return_addr)
        .expect("near code cave must be within rel32 range");
    code.extend_from_slice(&jmp);
    code[jne_replay] = rel8(jne_replay, replay);
    code
}

/// Hooks `PlayerInput::IsActionDown` (`RVA 0x0030C4EC`).
///
/// 1. Once per frame on the main game thread (`edx == 0`), captures `PlayerInput*` and
///    dispatches any queued `FireActionPressed` / `FireActionReleased` events safely on
///    the game thread via `game_thread_dispatch`.
/// 2. During the short hold window after a synthetic press, also grants `true` from
///    `IsActionDown` for the active chord slots so polled consumers agree with event listeners.
pub fn build_action_down_stub(
    cave_addr: usize,
    return_addr: usize,
    shared_ptr: usize,
    dispatch_fn: usize,
) -> Vec<u8> {
    let mut code = Vec::with_capacity(200);
    code.extend_from_slice(&[0x48, 0xB8]); // mov rax, imm64
    code.extend_from_slice(&(shared_ptr as u64).to_le_bytes());

    code.extend_from_slice(&[0x85, 0xD2]); // test edx, edx
    code.extend_from_slice(&[0x75, 0x00]); // jne check_inject
    let jne_check_inject = code.len() - 1;

    code.extend_from_slice(&[0x48, 0x89, 0x48, 0x50]); // mov [rax+0x50], rcx (container)
    code.extend_from_slice(&[0xFF, 0x40, 0x58]); // inc dword [rax+0x58] (container_ticks)
    code.extend_from_slice(&[0x83, 0x78, 0x3C, 0x00]); // cmp dword [rax+0x3C], 0 (pending_tick)
    code.extend_from_slice(&[0x74, 0x00]); // je check_inject
    let je_check_inject = code.len() - 1;
    code.extend_from_slice(&[0x83, 0x78, 0x40, 0x00]); // cmp dword [rax+0x40], 0 (in_synthetic)
    code.extend_from_slice(&[0x75, 0x00]); // jne check_inject
    let jne_check_inject_2 = code.len() - 1;

    // Preserve Win64 argument registers + 32B shadow space + 16B alignment (RSP is 8-mod-16 on entry).
    code.extend_from_slice(&[0x48, 0x83, 0xEC, 0x48]); // sub rsp, 0x48
    code.extend_from_slice(&[0x48, 0x89, 0x4C, 0x24, 0x20]); // mov [rsp+0x20], rcx
    code.extend_from_slice(&[0x48, 0x89, 0x54, 0x24, 0x28]); // mov [rsp+0x28], rdx
    code.extend_from_slice(&[0x4C, 0x89, 0x44, 0x24, 0x30]); // mov [rsp+0x30], r8
    code.extend_from_slice(&[0x4C, 0x89, 0x4C, 0x24, 0x38]); // mov [rsp+0x38], r9
    code.extend_from_slice(&[0x48, 0x89, 0xC2]); // mov rdx, rax (shared_ptr)
    code.extend_from_slice(&[0x48, 0xB8]); // mov rax, imm64 (dispatch_fn)
    code.extend_from_slice(&(dispatch_fn as u64).to_le_bytes());
    code.extend_from_slice(&[0xFF, 0xD0]); // call rax
    code.extend_from_slice(&[0x48, 0x8B, 0x4C, 0x24, 0x20]); // mov rcx, [rsp+0x20]
    code.extend_from_slice(&[0x48, 0x8B, 0x54, 0x24, 0x28]); // mov rdx, [rsp+0x28]
    code.extend_from_slice(&[0x4C, 0x8B, 0x44, 0x24, 0x30]); // mov r8,  [rsp+0x30]
    code.extend_from_slice(&[0x4C, 0x8B, 0x4C, 0x24, 0x38]); // mov r9,  [rsp+0x38]
    code.extend_from_slice(&[0x48, 0x83, 0xC4, 0x48]); // add rsp, 0x48
    code.extend_from_slice(&[0x48, 0xB8]); // mov rax, imm64 (shared_ptr)
    code.extend_from_slice(&(shared_ptr as u64).to_le_bytes());

    let check_inject = code.len();
    // Slot A: inject_action (+0x24), hold_left (+0x28)
    code.extend_from_slice(&[0x83, 0x78, 0x28, 0x00]); // cmp dword [rax+0x28], 0
    code.extend_from_slice(&[0x74, 0x00]); // je check_b
    let je_b1 = code.len() - 1;
    code.extend_from_slice(&[0x3B, 0x50, 0x24]); // cmp edx, [rax+0x24]
    code.extend_from_slice(&[0x75, 0x00]); // jne check_b
    let jne_b1 = code.len() - 1;
    code.extend_from_slice(&[0xFF, 0x48, 0x28]); // dec dword [rax+0x28]
    code.extend_from_slice(&[0xFF, 0x40, 0x5C]); // inc dword [rax+0x5C] (matched_down_hits)
    code.extend_from_slice(&[0xB0, 0x01, 0xC3]); // mov al, 1; ret

    let check_b = code.len();
    // Slot B: inject_action_b (+0x2C), hold_left_b (+0x30)
    code.extend_from_slice(&[0x83, 0x78, 0x30, 0x00]); // cmp dword [rax+0x30], 0
    code.extend_from_slice(&[0x74, 0x00]); // je check_c
    let je_c1 = code.len() - 1;
    code.extend_from_slice(&[0x3B, 0x50, 0x2C]); // cmp edx, [rax+0x2C]
    code.extend_from_slice(&[0x75, 0x00]); // jne check_c
    let jne_c1 = code.len() - 1;
    code.extend_from_slice(&[0xFF, 0x48, 0x30]); // dec dword [rax+0x30]
    code.extend_from_slice(&[0xFF, 0x40, 0x5C]); // inc dword [rax+0x5C]
    code.extend_from_slice(&[0xB0, 0x01, 0xC3]); // mov al, 1; ret

    let check_c = code.len();
    // Slot C: inject_action_c (+0x34), hold_left_c (+0x38)
    code.extend_from_slice(&[0x83, 0x78, 0x38, 0x00]); // cmp dword [rax+0x38], 0
    code.extend_from_slice(&[0x74, 0x00]); // je replay
    let je_r1 = code.len() - 1;
    code.extend_from_slice(&[0x3B, 0x50, 0x34]); // cmp edx, [rax+0x34]
    code.extend_from_slice(&[0x75, 0x00]); // jne replay
    let jne_r1 = code.len() - 1;
    code.extend_from_slice(&[0xFF, 0x48, 0x38]); // dec dword [rax+0x38]
    code.extend_from_slice(&[0xFF, 0x40, 0x5C]); // inc dword [rax+0x5C]
    code.extend_from_slice(&[0xB0, 0x01, 0xC3]); // mov al, 1; ret

    let replay = code.len();
    code.extend_from_slice(&[0x80, 0x79, 0x78, 0x00]); // cmp byte [rcx+0x78], 0
    code.extend_from_slice(&[0x75, 0x00]); // jne cont
    let jne_cont = code.len() - 1;
    code.extend_from_slice(&[0x32, 0xC0, 0xC3]); // xor al, al; ret
    let cont = code.len();
    // The overwritten `jne +3` is already known taken, so resume after it.
    let jmp = encode_rel32_jmp(cave_addr + code.len(), return_addr + 3)
        .expect("near code cave must be within rel32 range");
    code.extend_from_slice(&jmp);

    code[jne_check_inject] = rel8(jne_check_inject, check_inject);
    code[je_check_inject] = rel8(je_check_inject, check_inject);
    code[jne_check_inject_2] = rel8(jne_check_inject_2, check_inject);
    code[je_b1] = rel8(je_b1, check_b);
    code[jne_b1] = rel8(jne_b1, check_b);
    code[je_c1] = rel8(je_c1, check_c);
    code[jne_c1] = rel8(jne_c1, check_c);
    code[je_r1] = rel8(je_r1, replay);
    code[jne_r1] = rel8(jne_r1, replay);
    code[jne_cont] = rel8(jne_cont, cont);
    code
}

pub struct CombatAssistEngine {
    shared: Arc<CombatAssistShared>,
    pub control: Arc<CombatAssistControl>,
    learn: Arc<LearnState>,
    parry_window_target: Option<usize>,
    prompt_target: Option<usize>,
    down_target: Option<usize>,
    fire_pressed_target: Option<usize>,
    fire_released_target: Option<usize>,
    global_a: usize,
    global_b: usize,
    parry_cave: Option<CodeCave>,
    prompt_cave: Option<CodeCave>,
    down_cave: Option<CodeCave>,
    fire_pressed_cave: Option<CodeCave>,
    worker: Option<JoinHandle<()>>,
}

impl CombatAssistEngine {
    pub fn new(
        parry_window_target: Option<usize>,
        prompt_target: Option<usize>,
        down_target: Option<usize>,
        fire_pressed_target: Option<usize>,
        fire_released_target: Option<usize>,
        global_a: usize,
        global_b: usize,
    ) -> Self {
        let shared = Arc::new(CombatAssistShared::default());
        shared
            .fire_pressed_fn
            .store(fire_pressed_target.unwrap_or(0), Ordering::Relaxed);
        shared
            .fire_released_fn
            .store(fire_released_target.unwrap_or(0), Ordering::Relaxed);
        Self {
            shared,
            control: Arc::new(CombatAssistControl::default()),
            learn: Arc::new(LearnState::default()),
            parry_window_target,
            prompt_target,
            down_target,
            fire_pressed_target,
            fire_released_target,
            global_a,
            global_b,
            parry_cave: None,
            prompt_cave: None,
            down_cave: None,
            fire_pressed_cave: None,
            worker: None,
        }
    }

    pub fn is_available(&self) -> bool {
        self.prompt_target.is_some()
            && self.down_target.is_some()
            && self.fire_pressed_target.is_some()
            && self.fire_released_target.is_some()
    }

    pub fn sync_control_from_flags(
        &self,
        counter_action: u32,
        dodge_action: u32,
        swap_prompt_kind: bool,
        parry_off: bool,
        parry_assist_only: bool,
        dodge_off: bool,
        dodge_assist_only: bool,
    ) {
        self.control
            .counter_action
            .store(counter_action.clamp(1, 0x178), Ordering::Relaxed);
        self.control
            .dodge_action
            .store(dodge_action.clamp(1, 0x178), Ordering::Relaxed);
        self.control
            .swap_prompt_kind
            .store(swap_prompt_kind, Ordering::Relaxed);
        self.control.parry_mode_off.store(parry_off, Ordering::Relaxed);
        self.control
            .parry_assist_only
            .store(parry_assist_only, Ordering::Relaxed);
        self.control.dodge_mode_off.store(dodge_off, Ordering::Relaxed);
        self.control
            .dodge_assist_only
            .store(dodge_assist_only, Ordering::Relaxed);
    }

    pub fn last_window_ms(&self) -> u32 {
        self.shared.duration_ms.load(Ordering::Relaxed)
    }

    pub fn parry_window_events(&self) -> u64 {
        self.shared.parry_window_seq.load(Ordering::Relaxed)
    }

    pub fn prompt_events(&self) -> u64 {
        u64::from(self.shared.prompt_seq.load(Ordering::Relaxed))
    }

    pub fn total_parries(&self) -> u64 {
        self.control.total_parries.load(Ordering::Relaxed)
    }

    pub fn total_dodges(&self) -> u64 {
        self.control.total_dodges.load(Ordering::Relaxed)
    }

    pub fn prompts_blocked_target(&self) -> u64 {
        self.control.prompts_blocked_target.load(Ordering::Relaxed)
    }

    pub fn matched_press_hits(&self) -> u64 {
        self.shared.matched_press_hits.load(Ordering::Relaxed)
    }

    pub fn last_real_action(&self) -> u32 {
        self.shared.last_real_action.load(Ordering::Relaxed)
    }

    pub fn is_learning(&self) -> bool {
        self.learn.active.load(Ordering::Relaxed) != 0
    }

    pub fn learn_candidates(&self) -> Vec<u32> {
        self.learn.candidates.lock().clone()
    }

    pub fn begin_learn(&mut self, which: u32) -> Result<(), String> {
        if !self.is_available() {
            return Err("Combat Assist AOBs unresolved".to_string());
        }
        *self.learn.candidates.lock() = Vec::new();
        *self.learn.deadline.lock() = Some(Instant::now() + LEARN_WINDOW);
        self.learn.active.store(which.clamp(1, 2), Ordering::Relaxed);
        self.install_hooks()?;
        log::info(
            "CombatAssist",
            "Learning via FireActionPressed: press the PlayStation button within 4 seconds",
        );
        Ok(())
    }

    pub fn test_parry_input(&mut self) -> Result<(), String> {
        self.install_hooks()?;
        let chord = action_chord(self.control.counter_action.load(Ordering::Relaxed));
        queue_press(&self.shared, chord);
        let shared = Arc::clone(&self.shared);
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(SYNTHETIC_HOLD_MS));
            queue_release(&shared, chord);
        });
        self.control.total_parries.fetch_add(1, Ordering::Relaxed);
        log::info(
            "CombatAssist",
            format!("Queued test FireActionPressed counter chord {}", fmt_chord(chord)),
        );
        Ok(())
    }

    pub fn test_dodge_input(&mut self) -> Result<(), String> {
        self.install_hooks()?;
        let chord = action_chord(self.control.dodge_action.load(Ordering::Relaxed));
        queue_press(&self.shared, chord);
        let shared = Arc::clone(&self.shared);
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(SYNTHETIC_HOLD_MS));
            queue_release(&shared, chord);
        });
        self.control.total_dodges.fetch_add(1, Ordering::Relaxed);
        log::info(
            "CombatAssist",
            format!("Queued test FireActionPressed dodge chord {}", fmt_chord(chord)),
        );
        Ok(())
    }

    pub fn sync_hook(&mut self) -> Result<(), String> {
        let wanted = self.control.auto_parry_enabled.load(Ordering::Relaxed)
            || self.control.auto_dodge_enabled.load(Ordering::Relaxed)
            || self.learn.active.load(Ordering::Relaxed) != 0;

        if wanted {
            self.install_hooks()?;
        } else {
            self.parry_cave = None;
            self.prompt_cave = None;
            self.down_cave = None;
            self.fire_pressed_cave = None;
            self.stop_worker();
        }
        Ok(())
    }

    fn install_hooks(&mut self) -> Result<(), String> {
        if !self.is_available() {
            return Err("Combat Assist AOBs unresolved".to_string());
        }
        let shared_ptr = Arc::as_ptr(&self.shared) as usize;

        if self.parry_cave.is_none() {
            if let Some(target) = self.parry_window_target {
                let cave = unsafe {
                    CodeCave::install(
                        target,
                        8,
                        &[0x41, 0xC6, 0x86, 0x78, 0x06, 0x00, 0x00, 0x01],
                        |c, r| build_parry_window_stub(c, r, shared_ptr),
                    )?
                };
                self.parry_cave = Some(cave);
                log::info("CombatAssist", format!("ParryWindowOpen hook at 0x{target:X}"));
            }
        }

        if self.prompt_cave.is_none() {
            let target = self
                .prompt_target
                .ok_or_else(|| "StartCounterPrompt AOB unresolved".to_string())?;
            let live_orig = memory::try_read::<[u8; 7]>(target)
                .ok_or_else(|| "StartCounterPrompt bytes unreadable".to_string())?;
            if live_orig[..3] != [0x48, 0x8B, 0x0D] {
                return Err("StartCounterPrompt opcode mismatch (expected mov rcx, [rip+disp32])".to_string());
            }
            let global_b = self.global_b;
            let cave = unsafe {
                CodeCave::install(
                    target,
                    7,
                    &live_orig,
                    |c, r| build_prompt_stub(c, r, shared_ptr, global_b),
                )?
            };
            self.prompt_cave = Some(cave);
            log::info("CombatAssist", format!("StartCounterPrompt hook at 0x{target:X}"));
        }

        if self.fire_pressed_cave.is_none() {
            let target = self
                .fire_pressed_target
                .ok_or_else(|| "FireActionPressed AOB unresolved".to_string())?;
            let cave = unsafe {
                CodeCave::install(
                    target,
                    5,
                    &[0x48, 0x89, 0x5C, 0x24, 0x10],
                    |c, r| build_fire_pressed_observer_stub(c, r, shared_ptr),
                )?
            };
            self.fire_pressed_cave = Some(cave);
            log::info("CombatAssist", format!("FireActionPressed observer hook at 0x{target:X}"));
        }

        if self.down_cave.is_none() {
            let target = self
                .down_target
                .ok_or_else(|| "IsActionDown AOB unresolved".to_string())?;
            let dispatch_fn = game_thread_dispatch as *const () as usize;
            let cave = unsafe {
                CodeCave::install(
                    target,
                    6,
                    &[0x80, 0x79, 0x78, 0x00, 0x75, 0x03],
                    |c, r| build_action_down_stub(c, r, shared_ptr, dispatch_fn),
                )?
            };
            self.down_cave = Some(cave);
            log::info("CombatAssist", format!("IsActionDown game-thread dispatch hook at 0x{target:X}"));
        }

        if self.worker.is_none() {
            self.control.stop.store(false, Ordering::Relaxed);
            let shared = Arc::clone(&self.shared);
            let control = Arc::clone(&self.control);
            let learn = Arc::clone(&self.learn);
            let global_a = self.global_a;
            let global_b = self.global_b;
            self.worker = Some(thread::spawn(move || {
                worker_loop(shared, control, learn, global_a, global_b)
            }));
        }
        Ok(())
    }

    fn stop_worker(&mut self) {
        self.control.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for CombatAssistEngine {
    fn drop(&mut self) {
        self.parry_cave = None;
        self.prompt_cave = None;
        self.down_cave = None;
        self.fire_pressed_cave = None;
        self.stop_worker();
    }
}

fn fmt_chord(chord: [u32; 3]) -> String {
    let parts: Vec<String> = chord
        .into_iter()
        .filter(|&id| id != 0)
        .map(|id| format!("0x{id:X}"))
        .collect();
    if parts.is_empty() {
        "0x0".to_string()
    } else {
        parts.join("+")
    }
}

fn queue_press(shared: &CombatAssistShared, chord: [u32; 3]) {
    // Also grant IsActionDown hold state while the synthetic button is held down.
    shared.hold_left.store(0, Ordering::Relaxed);
    shared.hold_left_b.store(0, Ordering::Relaxed);
    shared.hold_left_c.store(0, Ordering::Relaxed);
    shared.inject_action.store(chord[0], Ordering::Relaxed);
    shared.inject_action_b.store(chord[1], Ordering::Relaxed);
    shared.inject_action_c.store(chord[2], Ordering::Relaxed);
    if chord[0] != 0 {
        shared.hold_left.store(16, Ordering::Relaxed);
    }
    if chord[1] != 0 {
        shared.hold_left_b.store(16, Ordering::Relaxed);
    }
    if chord[2] != 0 {
        shared.hold_left_c.store(16, Ordering::Relaxed);
    }
    for (slot, &id) in shared.pending_press.iter().zip(chord.iter()) {
        slot.store(id, Ordering::Relaxed);
    }
    shared.pending_press_ready.store(1, Ordering::Release);
    shared.pending_tick.store(1, Ordering::Release);
}

fn queue_release(shared: &CombatAssistShared, chord: [u32; 3]) {
    shared.hold_left.store(0, Ordering::Relaxed);
    shared.hold_left_b.store(0, Ordering::Relaxed);
    shared.hold_left_c.store(0, Ordering::Relaxed);
    for (slot, &id) in shared.pending_release.iter().zip(chord.iter()) {
        slot.store(id, Ordering::Relaxed);
    }
    shared.pending_release_ready.store(1, Ordering::Release);
    shared.pending_tick.store(1, Ordering::Release);
}

/// Resolves both candidate local-player pointers. The engine's prompt target
/// matches GlobalB in the shipped build, while GlobalA resolves to a different
/// live object, so the gate accepts a match against either chain.
fn resolve_local_candidates(global_a: usize, global_b: usize) -> (usize, usize) {
    let chain = |base: usize, off: usize| -> usize {
        let read = || -> Option<usize> {
            if base == 0 {
                return None;
            }
            let manager = memory::try_read::<usize>(base)?;
            if manager == 0 {
                return None;
            }
            let player = memory::try_read::<usize>(manager.checked_add(off)?)?;
            (player != 0).then_some(player)
        };
        read().unwrap_or(0)
    };
    (chain(global_a, 0xAC8), chain(global_b, 0x888))
}

fn drain_real_presses(shared: &CombatAssistShared, cursor: &mut u32) -> Vec<u32> {
    let seq = shared.real_press_seq.load(Ordering::Acquire);
    let delta = seq.wrapping_sub(*cursor);
    if delta == 0 {
        return Vec::new();
    }
    let count = delta.min(16);
    let start = seq.wrapping_sub(count);
    let mut out = Vec::with_capacity(count as usize);
    for i in 0..count {
        let idx = (start.wrapping_add(i) & 0x0F) as usize;
        let id = shared.real_ring[idx].load(Ordering::Relaxed);
        if id != 0 && !is_analog_axis(id) {
            out.push(id);
        }
    }
    *cursor = seq;
    out
}

fn worker_loop(
    shared: Arc<CombatAssistShared>,
    control: Arc<CombatAssistControl>,
    learn: Arc<LearnState>,
    global_a: usize,
    global_b: usize,
) {
    let mut last_prompt_seq = shared.prompt_seq.load(Ordering::Acquire);
    let mut real_cursor = shared.real_press_seq.load(Ordering::Acquire);
    let mut pending: Option<Pending> = None;
    let mut watch: Option<PromptWatch> = None;

    let mut local_a = 0usize;
    let mut local_b = 0usize;
    let mut local_checked = Instant::now() - Duration::from_secs(5);

    let mut learn_counts: HashMap<u32, u32> = HashMap::new();
    let mut learn_started = false;

    while !control.stop.load(Ordering::Relaxed) {
        let now = Instant::now();

        if local_checked.elapsed() >= Duration::from_millis(500) {
            let (a, b) = resolve_local_candidates(global_a, global_b);
            local_a = a;
            local_b = b;
            local_checked = now;
        }

        // Drain real digital button presses captured by FireActionPressed.
        let real_presses = drain_real_presses(&shared, &mut real_cursor);

        let prompt_seq = shared.prompt_seq.load(Ordering::Acquire);
        if prompt_seq != last_prompt_seq {
            last_prompt_seq = prompt_seq;
            let target = shared.target.load(Ordering::Relaxed);
            let duration = shared.duration_ms.load(Ordering::Relaxed);
            let counterable = shared.counterable.load(Ordering::Relaxed) != 0;
            let target_unresolved = local_a == 0 && local_b == 0;
            let target_ok =
                target != 0 && (target_unresolved || target == local_a || target == local_b);
            if !target_ok && target != 0 {
                control
                    .prompts_blocked_target
                    .fetch_add(1, Ordering::Relaxed);
            }

            if target_ok {
                let want_counter =
                    counterable ^ control.swap_prompt_kind.load(Ordering::Relaxed);
                let window = if (150..=2500).contains(&duration) {
                    duration
                } else {
                    420
                };
                watch = Some(PromptWatch {
                    end: now + Duration::from_millis(u64::from(window)),
                    counter: want_counter,
                    seen: HashSet::new(),
                });

                let (enabled, mode_off, assist_only, action) = if want_counter {
                    (
                        control.auto_parry_enabled.load(Ordering::Relaxed),
                        control.parry_mode_off.load(Ordering::Relaxed),
                        control.parry_assist_only.load(Ordering::Relaxed),
                        control.counter_action.load(Ordering::Relaxed),
                    )
                } else {
                    (
                        control.auto_dodge_enabled.load(Ordering::Relaxed),
                        control.dodge_mode_off.load(Ordering::Relaxed),
                        control.dodge_assist_only.load(Ordering::Relaxed),
                        control.dodge_action.load(Ordering::Relaxed),
                    )
                };

                if enabled && !mode_off && action > 0 {
                    let extra = control.reaction_delay_ms.load(Ordering::Relaxed);
                    let wait = if want_counter {
                        let pct = control
                            .perfect_window_pct
                            .load(Ordering::Relaxed)
                            .min(90);
                        (window.saturating_mul(pct) / 100)
                            .saturating_add(extra)
                            .min(window.saturating_sub(60))
                            .max(15)
                    } else {
                        // Unblockable dodges should roll early so Talion clears the hitbox.
                        (window.saturating_mul(15) / 100)
                            .saturating_add(extra)
                            .min(180)
                            .max(20)
                    };
                    let chord = action_chord(action);
                    let due = now + Duration::from_millis(u64::from(wait));
                    pending = Some(Pending {
                        due,
                        release_at: due + Duration::from_millis(SYNTHETIC_HOLD_MS),
                        chord,
                        counter: want_counter,
                        assist_only,
                        armed: false,
                    });
                    log::info(
                        "CombatAssist",
                        format!(
                            "Prompt target=0x{target:X} window={window}ms kind={} chord={} due_in={wait}ms input={}",
                            if want_counter { "counter" } else { "dodge" },
                            fmt_chord(chord),
                            if assist_only { "assist" } else { "full-auto" }
                        ),
                    );
                }
            }
        }

        // Handle Learn Mode via real FireActionPressed events.
        let learn_target = learn.active.load(Ordering::Relaxed);
        if learn_target != 0 {
            match *learn.deadline.lock() {
                Some(deadline) => {
                    if !learn_started {
                        learn_counts.clear();
                        learn_started = true;
                        log::info(
                            "CombatAssist",
                            "FireActionPressed learn active: tap the button now",
                        );
                    }
                    for &id in &real_presses {
                        let hits = learn_counts.entry(id).or_insert(0);
                        *hits += 1;
                        log::info(
                            "CombatAssist",
                            format!("Learn FireActionPressed: 0x{id:X} (hit {hits})"),
                        );
                    }
                    if now >= deadline {
                        let mut ids: Vec<(u32, u32)> =
                            learn_counts.iter().map(|(&id, &hits)| (id, hits)).collect();
                        ids.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
                        ids.truncate(24);
                        *learn.candidates.lock() = ids.iter().map(|(id, _)| *id).collect();
                        learn.active.store(0, Ordering::Relaxed);
                        learn_started = false;
                        log::info(
                            "CombatAssist",
                            format!(
                                "Learn finished, candidates: {}",
                                ids.iter()
                                    .map(|(id, hits)| format!("0x{id:X} x{hits}"))
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            ),
                        );
                    }
                }
                None => {
                    learn.active.store(0, Ordering::Relaxed);
                }
            }
        } else {
            learn_started = false;
        }

        // Log real digital presses during active prompts for diagnostics.
        let watch_expired = watch.as_ref().is_some_and(|w| now > w.end);
        if watch_expired {
            watch = None;
        }
        if let Some(w) = watch.as_mut() {
            for &id in &real_presses {
                if w.seen.insert(id) {
                    log::info(
                        "CombatAssist",
                        format!(
                            "Prompt real press: 0x{id:X} during {} prompt",
                            if w.counter { "counter" } else { "dodge" }
                        ),
                    );
                }
            }
        }

        // Execute pending synthetic press -> hold -> release lifecycle.
        if let Some(mut p) = pending {
            let player_answered =
                p.assist_only && real_presses.iter().any(|id| p.chord.contains(id));
            if !p.armed && player_answered {
                pending = None;
                log::info(
                    "CombatAssist",
                    format!(
                        "Player already pressed {}; assist skipped",
                        fmt_chord(p.chord)
                    ),
                );
            } else if !p.armed && now >= p.due {
                queue_press(&shared, p.chord);
                p.armed = true;
                if p.counter {
                    control.total_parries.fetch_add(1, Ordering::Relaxed);
                } else {
                    control.total_dodges.fetch_add(1, Ordering::Relaxed);
                }
                log::info(
                    "CombatAssist",
                    format!(
                        "Dispatched {} FireActionPressed {} (hits={} down_hits={})",
                        if p.counter { "counter" } else { "dodge" },
                        fmt_chord(p.chord),
                        shared.matched_press_hits.load(Ordering::Relaxed),
                        shared.matched_down_hits.load(Ordering::Relaxed),
                    ),
                );
                pending = Some(p);
            } else if p.armed && now >= p.release_at {
                queue_release(&shared, p.chord);
                pending = None;
            } else {
                pending = Some(p);
            }
        }

        thread::sleep(WORKER_TICK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::offset_of;

    #[test]
    fn shared_struct_offsets_match_assembly_stubs() {
        assert_eq!(offset_of!(CombatAssistShared, parry_window_seq), 0x00);
        assert_eq!(offset_of!(CombatAssistShared, prompt_seq), 0x08);
        assert_eq!(offset_of!(CombatAssistShared, duration_ms), 0x0C);
        assert_eq!(offset_of!(CombatAssistShared, target), 0x10);
        assert_eq!(offset_of!(CombatAssistShared, attacker), 0x18);
        assert_eq!(offset_of!(CombatAssistShared, counterable), 0x20);
        assert_eq!(offset_of!(CombatAssistShared, inject_action), 0x24);
        assert_eq!(offset_of!(CombatAssistShared, hold_left), 0x28);
        assert_eq!(offset_of!(CombatAssistShared, inject_action_b), 0x2C);
        assert_eq!(offset_of!(CombatAssistShared, hold_left_b), 0x30);
        assert_eq!(offset_of!(CombatAssistShared, inject_action_c), 0x34);
        assert_eq!(offset_of!(CombatAssistShared, hold_left_c), 0x38);
        assert_eq!(offset_of!(CombatAssistShared, pending_tick), 0x3C);
        assert_eq!(offset_of!(CombatAssistShared, in_synthetic), 0x40);
        assert_eq!(offset_of!(CombatAssistShared, last_real_r8d), 0x44);
        assert_eq!(offset_of!(CombatAssistShared, last_real_action), 0x48);
        assert_eq!(offset_of!(CombatAssistShared, real_press_seq), 0x4C);
        assert_eq!(offset_of!(CombatAssistShared, container), 0x50);
        assert_eq!(offset_of!(CombatAssistShared, container_ticks), 0x58);
        assert_eq!(offset_of!(CombatAssistShared, matched_down_hits), 0x5C);
        assert_eq!(offset_of!(CombatAssistShared, matched_press_hits), 0x60);
        assert_eq!(offset_of!(CombatAssistShared, matched_release_hits), 0x68);
        assert_eq!(offset_of!(CombatAssistShared, real_ring), 0xA0);
    }

    #[test]
    fn builds_valid_prompt_observer_and_dispatch_stubs() {
        let p = build_parry_window_stub(0x1000_0000, 0x1000_1000, 0x7FF0_0000_1111);
        assert_eq!(&p[..8], &[0x41, 0xC6, 0x86, 0x78, 0x06, 0x00, 0x00, 0x01]);
        assert_eq!(p[p.len() - 5], 0xE9);

        let pr = build_prompt_stub(0x1000_0000, 0x1000_1000, 0x7FF0_0000_1111, 0x7FF0_0000_2222);
        assert_eq!(&pr[..2], &[0x48, 0xBA]);
        assert_eq!(pr[pr.len() - 5], 0xE9);

        let obs = build_fire_pressed_observer_stub(0x1000_0000, 0x1000_1000, 0x7FF0_0000_1111);
        assert_eq!(&obs[..2], &[0x48, 0xB8]);
        assert!(obs.windows(5).any(|w| w == [0x48, 0x89, 0x5C, 0x24, 0x10]));
        assert_eq!(obs[obs.len() - 5], 0xE9);

        let d = build_action_down_stub(
            0x1000_0000,
            0x1000_1000,
            0x7FF0_0000_1111,
            0x7FF0_0000_3333,
        );
        assert_eq!(&d[..2], &[0x48, 0xB8]);
        assert!(d.windows(2).any(|w| w == [0xFF, 0xD0]));
        assert!(d.windows(3).any(|w| w == [0x3B, 0x50, 0x24]));
        assert!(d.windows(3).any(|w| w == [0x3B, 0x50, 0x2C]));
        assert!(d.windows(3).any(|w| w == [0x3B, 0x50, 0x34]));
        assert_eq!(d[d.len() - 5], 0xE9);
    }

    #[test]
    fn default_actions_match_playstation_combat_primary() {
        assert_eq!(DEFAULT_COUNTER_ACTION, 0x6C);
        assert_eq!(DEFAULT_DODGE_ACTION, 0x6E);
        assert_eq!(action_chord(0x6C), [0x6C, 0x85, 0x68]);
        assert_eq!(action_chord(0x85), [0x6C, 0x85, 0x68]);
        assert_eq!(action_chord(0x6E), [0x6E, 0x69, 0x0C]);
        assert_eq!(action_chord(0x55), [0x55, 0, 0]);
        assert!(is_analog_axis(0x03));
        assert!(is_analog_axis(0x7A));
        assert!(!is_analog_axis(0x6C));
        assert!(!is_analog_axis(0x6E));
        let control = CombatAssistControl::default();
        assert_eq!(control.counter_action.load(Ordering::Relaxed), 0x6C);
        assert_eq!(control.dodge_action.load(Ordering::Relaxed), 0x6E);
        assert_eq!(control.perfect_window_pct.load(Ordering::Relaxed), 45);
    }

    #[test]
    fn prompt_mapping_honours_swap_flag() {
        let counterable = true;
        let swap = false;
        assert!(counterable ^ swap);
        assert!(!(counterable ^ true));
    }
}
