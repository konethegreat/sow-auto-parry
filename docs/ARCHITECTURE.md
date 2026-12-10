# Architecture

`sow_auto_parry.dll` is a native x86_64 Rust DLL plugin for *Middle-earth: Shadow of War* (Steam v1.21, `ShadowOfWar.exe` v1.0.8874.0). Instead of simulating keyboard/mouse inputs via Win32 `SendInput`, it hooks directly into the engine's combat prompt lifecycle and dispatches native `PlayerInput` action events on the main game thread.

## High-Level Pipeline

```text
Enemy attack begins
  -> StartCounterPrompt (RVA 0x004E6910)
       Captures: target player (rsi), attacker (rbx), window_ms (r13d), counterable ([rbx+0x67B])
  -> Worker thread (2 ms tick)
       Filters target against LocalPlayer (GlobalB + 0x888 / GlobalA + 0xAC8)
       Schedules Counter at perfect_window_pct (default 45%) or Dodge at 15% (capped at 180 ms)
       Arms pending_press + hold_left in CombatAssistShared (lock-free #[repr(C)])
  -> Main game thread: PlayerInput::IsActionDown (RVA 0x0030C4EC, edx == 0 once per frame)
       Calls game_thread_dispatch(PlayerInput*, CombatAssistShared*)
       Invokes PlayerInput::FireActionPressed (RVA 0x00439CA4) for the action chord
       Returns true from IsActionDown during the 55 ms synthetic hold window
  -> 55 ms later
       Worker arms pending_release; game_thread_dispatch invokes PlayerInput::FireActionReleased (RVA 0x0043A074)
```

## Hook Sites (Steam v1.21 / ImageBase `0x140000000`)

| Signature ID | RVA | Role |
| :--- | :--- | :--- |
| `counter_prompt_hook` | `0x004E6910` | Captures `target`, `attacker`, `duration_ms`, and `counterable` flag after `[rbx+0x67B]` is written. |
| `parry_window_open_hook` | `0x004D0321` | Passive telemetry counter when `ParryWindowOpen = 1` is set on an attacker. |
| `fire_action_pressed` | `0x00439CA4` | Native action-pressed dispatcher. Observed passively to capture `last_real_r8d` and digital presses in a 16-entry lock-free ring buffer (powering Learn Mode and Assist Only). Also called directly on the game thread for synthetic presses. |
| `fire_action_released` | `0x0043A074` | Native action-released dispatcher. Called on the game thread 55 ms after a synthetic press to mirror a real button release. |
| `combat_input_down` | `0x0030C4EC` | `PlayerInput::IsActionDown`. Once per frame (`edx == 0`), captures `PlayerInput*` and runs `game_thread_dispatch`. Grants `true` for active chord slots during the 55 ms hold window. |
| `get_local_player` | `0x001A7E70` | Resolves `GlobalA` alongside `GlobalB` from `counter_prompt_hook` to filter out enemy-vs-enemy prompts. |

## Why `FireActionPressed` Works Across All Input Devices

Shadow of War's LithTech/Firebird input layer maps physical devices (PlayStation via Steam Input, Xbox XInput, and Keyboard & Mouse) into a unified logical `EActions` table (`0..0x178`):

- `0x6C` (`CombatPrimary02`) + `0x68` (`PredEval_Y`): Counter (Triangle / Y / RMB)
- `0x6E` (`CombatPrimary04`) + `0x69` (`PredEval_A`) + `0x0C` (`Jump`): Dodge / Roll (Cross / A / Space)

When `PlayerInput::FireActionPressed(PlayerInput*, action_id, r8d)` runs, it broadcasts the event to all four engine listeners (`[GlobalB + 0xA60]`, `[GlobalB + 0xE38]`, `[GlobalB + 0xE58]->vtable[0x80]`, and `[PlayerInput + 0x150]->vtable[0x10]`). Because our observer captures `last_real_r8d` from real presses and sets `in_synthetic = 1` around synthetic calls, re-entrancy is prevented and the active device state is preserved.

## Safety & Memory Guarantees

- **Near Code-Cave Slab**: A 256 KiB RWX slab is pre-allocated within +/- 2 GiB of `ShadowOfWar.exe` (`src/core/patch.rs`), ensuring 5-byte `E9 rel32` detours always stay in range without touching neighboring instructions.
- **Original-Byte Validation**: Every `CodeCave::install` verifies the live target bytes against expected original bytes before patching and restores them verbatim on `Drop` (disable or `CTRL + END` unload).
- **ABI & Layout Verification**: `CombatAssistShared` is `#[repr(C)]` with unit-tested `std::mem::offset_of!` assertions matching every assembly stub offset, and `build_action_down_stub` allocates 72 bytes (`0x48`) of stack frame + Win64 shadow space to maintain 16-byte alignment before `call game_thread_dispatch`.
- **Fail-Safe AOB Scanning**: Every signature must match uniquely (`scan_unique`). On unsupported builds, zero hooks are installed and the game continues running normally.
