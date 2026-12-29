# Auto Perfect Parry & Auto Dodge - Middle-earth: Shadow of War

[![Nexus Mods](https://img.shields.io/badge/Nexus%20Mods-Mod%20%23312-DA8E35?logo=nexusmods&logoColor=white)](https://www.nexusmods.com/middleearthshadowofwar/mods/312)
[![CI](https://github.com/konethegreat/sow-auto-parry/actions/workflows/ci.yml/badge.svg)](https://github.com/konethegreat/sow-auto-parry/actions/workflows/ci.yml)
[![Rust](https://img.shields.io/badge/Rust-x86__64%20DLL-000000?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

A lightweight, standalone Rust DLL plugin for *Middle-earth: Shadow of War* (v1.21 Steam, GOG, and compatible builds) that automatically lands **Perfect Counters (Fatal Counters)** on counterable enemy attacks and **Auto Dodges** unblockable (red) attacks.

- **Download on Nexus Mods**: https://www.nexusmods.com/middleearthshadowofwar/mods/312
- **Native Engine Events**: Hooks `StartCounterPrompt` and dispatches native `PlayerInput::FireActionPressed` / `FireActionReleased` directly on the main game thread (zero `SendInput` macros, zero keyboard hijacking).
- **All Input Devices Supported**: Works natively with **PlayStation (DualShock 4 / DualSense via Steam Input)**, **Xbox**, and **Keyboard & Mouse**, with a built-in **Learn Button** remapper for custom layouts.

---

## Features

- **Auto Perfect Parry (Fatal Counter)**: Tuned to the verified `45%` prompt-window sweet spot out of the box (live-adjustable from `10%` to `85%`).
- **Auto Dodge (Unblockable Attacks)**: Fires early (`15%` of the prompt window, capped at `180 ms`) so Talion rolls clear before impact.
- **3 Modes Per Action**:
  - `FullAuto`: Automatically answers every prompt targeting Talion.
  - `AssistOnly`: Only triggers if you did not already press Counter / Dodge yourself.
  - `Off`: Disables that prompt kind independently.
- **Zero Hotkey Conflict with `SoW_ModMenu.dll`**: Uses **`HOME`** (or **`F11`**) for the compact settings menu, keeping `INSERT` and `F9` free for *Simple Shadow Of War Mod Menu*.
- **Optional Headless Mode**: Set `enable_overlay = false` in `plugins\sow_auto_parry.toml` to run with zero DX11 overlay hook.
- **Clean Runtime Unload**: Press **`CTRL + END`** (or click **Unload DLL**) to restore every original byte and safely eject while the game keeps running.

---

## Requirements

- [Survivalzeed's Shadow of War DLL Mod Loader](https://www.nexusmods.com/middleearthshadowofwar/mods/99)
- *Middle-earth: Shadow of War* (Steam v1.21 / `ShadowOfWar.exe` v1.0.8874.0)

## Installation

1. Install **Survivalzeed's DLL Mod Loader** into your `ShadowOfWar\x64\` folder (`bink2w64.dll` and `ShadowOfWarDllLoader.dll`).
2. Download the latest release from [Nexus Mods (#312)](https://www.nexusmods.com/middleearthshadowofwar/mods/312) or [GitHub Releases](https://github.com/konethegreat/sow-auto-parry/releases).
3. Extract `plugins\sow_auto_parry.dll` into `ShadowOfWar\x64\plugins\`.
4. Launch the game. Auto Perfect Parry (`45%`) and Auto Dodge are active automatically.

---

## Controls & Configuration

| Key / File | Action |
| :--- | :--- |
| **`HOME`** or **`F11`** | Toggle the compact in-game settings overlay |
| **`CTRL + END`** | Restore all hooks and cleanly unload `sow_auto_parry.dll` |
| `plugins\sow_auto_parry.toml` | Auto-generated config file (editable in-game or in any text editor) |
| `plugins\sow_auto_parry.log` | Diagnostic log for hook resolution and prompt events |

### Key Config Options (`plugins\sow_auto_parry.toml`)

```toml
auto_parry = true
auto_dodge = true
parry_mode = "FullAuto"       # "FullAuto", "AssistOnly", or "Off"
dodge_mode = "FullAuto"       # "FullAuto", "AssistOnly", or "Off"
perfect_window_pct = 45       # 10..85 (% of prompt window; 45% = Fatal Counter)
reaction_delay_ms = 0         # Extra delay in milliseconds (0..150)
counter_action_id = 108       # 0x6C = CombatPrimary02 (Triangle / Y / RMB)
dodge_action_id = 110         # 0x6E = CombatPrimary04 (Cross / A / Space)
swap_prompt_kind = false
enable_overlay = true         # Set false to run 100% headless (no DX11 hook)
toggle_vk = 36                # 0x24 = VK_HOME
eject_vk = 35                 # 0x23 = VK_END (with CTRL)
```

---

## Architecture & Building from Source

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the complete technical breakdown of the hook sites, `EActions` event dispatch, near code-cave slab, and lock-free shared-state layout.

```powershell
# Run unit tests (including offset_of! verification for all assembly stubs)
cargo test --lib

# Build release DLL and offline AOB verifier
cargo build --release

# Verify all 5 build-agnostic AOB signatures against ShadowOfWar.exe
.\target\release\aob-verify.exe "C:\Program Files (x86)\Steam\steamapps\common\ShadowOfWar\x64\ShadowOfWar.exe"
```

---

## Credits

- **Survivalzeed** for the [Shadow of War DLL Mod Loader](https://www.nexusmods.com/middleearthshadowofwar/mods/99)
- **veeenu & contributors** for [hudhook](https://github.com/veeenu/hudhook) (Rust DirectX 11 hooking framework)
- **Omar Cornut** for [Dear ImGui](https://github.com/ocornut/imgui)
- **Monolith Productions / Warner Bros. Games** for *Middle-earth: Shadow of War*

## License

Licensed under the [MIT License](LICENSE). Single-player use only.
