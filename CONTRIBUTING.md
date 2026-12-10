# Contributing

Contributions, bug reports, and signature updates for other game builds are welcome.

## Development Setup

1. Install the Rust toolchain (`rustup`, MSVC x86_64 target on Windows).
2. Run the unit test suite (includes `offset_of!` layout verification for all assembly stubs):
   ```powershell
   cargo test --lib
   ```
3. Build the release DLL and offline AOB verifier:
   ```powershell
   cargo build --release
   ```
4. Verify all 6 AOB signatures against your `ShadowOfWar.exe`:
   ```powershell
   .\target\release\aob-verify.exe "C:\Program Files (x86)\Steam\steamapps\common\ShadowOfWar\x64\ShadowOfWar.exe"
   ```
   Every signature must report `[OK]` with exactly `1` unique match.

## Reporting Bugs

When opening an issue, please include:
- Your game platform and executable version (e.g. Steam v1.21 / `1.0.8874.0`).
- Your input device (PlayStation via Steam Input, Xbox, or Keyboard & Mouse).
- The contents of `ShadowOfWar\x64\plugins\sow_auto_parry.log`.

## Pull Request Guidelines

- Keep hooks minimal, verified against original bytes before patching, and cleanly restored on disable/unload.
- Never use `SendInput` or OS-level fake keyboard/mouse injection for combat actions.
- Update `docs/ARCHITECTURE.md` and `README.md` if hook sites, shared-state offsets, or config keys change.
