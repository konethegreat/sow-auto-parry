# Changelog

All notable changes to this project are documented in this file.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [1.1.0] - 2026-12-29

### Fixed
- **Keyboard & Mouse Auto Parry out of the box**: Added `0x85` (`133`, default KB+M RMB Counter action) to the Counter chord (`[0x6C, 0x85, 0x68]`), fixing the issue where KB+M players only saw Auto Dodge work until manually changing `counter_action_id` to `133`. Credit to Nexus user `vexed10` for confirming ID `133` on default KB+M bindings.
- **Non-Steam / GOG / alternate build support**: Replaced hardcoded Steam-only `rel32` call and RIP-relative displacements in `parry_window_open_hook`, `counter_prompt_hook`, `fire_action_pressed`, and `fire_action_released` with build-agnostic wildcarded AOB patterns and dynamic `rel32` call resolution from `input_dispatch_callback`, and read live prologue bytes at `StartCounterPrompt` instead of asserting Steam's displacement.

## [1.0.0] - 2026-12-09

Published on Nexus Mods: https://www.nexusmods.com/middleearthshadowofwar/mods/312

### Added
- Standalone Rust DLL plugin (`sow_auto_parry.dll`) for *Middle-earth: Shadow of War* (Steam v1.21 / `ShadowOfWar.exe` v1.0.8874.0).
- Native game-thread `PlayerInput::FireActionPressed` and `PlayerInput::FireActionReleased` event dispatcher (works with PlayStation, Xbox, and Keyboard & Mouse without `SendInput`).
- Auto Perfect Parry (Fatal Counter) tuned to `45%` of the prompt window by default, adjustable live from `10%` to `85%`.
- Auto Dodge firing early (`15%` of window, capped at `180 ms`) on unblockable red attacks.
- Per-action modes: `FullAuto`, `AssistOnly`, and `Off`.
- Passive `FireActionPressed` observer with a lock-free ring buffer powering **Learn Counter** and **Learn Dodge** (with automatic input passthrough while learning so KB+M and controller buttons register cleanly).
- Compact DX11 Dear ImGui settings overlay (`HOME` or `F11`) that leaves `INSERT` and `F9` free for `Simple Shadow Of War Mod Menu`.
- Optional headless mode (`enable_overlay = false` in `plugins\sow_auto_parry.toml`).
- Clean runtime unload (`CTRL + END` or **Unload DLL** button) that restores all original bytes before ejecting.
- Offline `aob-verify` CLI to validate all 6 unique AOB signatures against `ShadowOfWar.exe`.
