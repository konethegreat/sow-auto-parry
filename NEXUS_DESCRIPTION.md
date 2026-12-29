[size=5][b]Auto Perfect Parry (Fatal Counter) & Auto Dodge[/b][/size]

A lightweight, standalone DLL plugin for [b]Middle-earth: Shadow of War (Steam v1.21)[/b] that automatically lands [b]Perfect Counters (Fatal Counters)[/b] on incoming attacks and [b]Auto Dodges[/b] unblockable (red) attacks.

Unlike macro scripts or keyboard emulators, this mod hooks the game's own [code]StartCounterPrompt[/code] and dispatches native [code]PlayerInput::FireActionPressed[/code] / [code]FireActionReleased[/code] events directly on the main game thread. That means it works natively with [b]PlayStation (DualShock 4 / DualSense), Xbox, and Keyboard & Mouse[/b] without stealing focus or simulating fake keypresses.

[size=4][b]Features[/b][/size]
[list]
[*][b]100% Auto Perfect Parry (Fatal Counter):[/b] Tuned to the verified [b]45%[/b] prompt-window sweet spot out of the box (live-adjustable from 10% to 85%).
[*][b]Auto Dodge (Unblockable Attacks):[/b] Automatically rolls early on red unblockable prompts so Talion clears the hitbox.
[*][b]3 Modes Per Action:[/b] [b]Full Auto[/b], [b]Assist Only[/b] (only steps in if you missed the button), or [b]Off[/b].
[*][b]Controller & Keyboard Native:[/b] Works with PlayStation, Xbox, and KB+M. Includes a built-in [b]Learn Button[/b] detector if you use custom remapped controls.
[*][b]Clean Co-existence with Other Mods:[/b] Uses [b]HOME[/b] (or [b]F11[/b]) for its compact in-game menu so [b]INSERT[/b] and [b]F9[/b] stay 100% free for [i]Simple Shadow Of War Mod Menu[/i].
[*][b]Optional Headless Mode:[/b] Set [code]enable_overlay = false[/code] in [code]plugins\sow_auto_parry.toml[/code] to run with zero DX11 overlay hook.
[*][b]Safe Clean Unload:[/b] Press [b]CTRL + END[/b] (or click Unload DLL) to restore all patched bytes cleanly while the game is still running.
[/list]

[size=4][b]Requirements[/b][/size]
[list]
[*][url=https://www.nexusmods.com/middleearthshadowofwar/mods/99]Survivalzeed's Shadow of War DLL Mod Loader[/url]
[*]Middle-earth: Shadow of War (Steam v1.21 / [code]ShadowOfWar.exe[/code] v1.0.8874.0)
[/list]

[size=4][b]Installation[/b][/size]
[list=1]
[*]Install [url=https://www.nexusmods.com/middleearthshadowofwar/mods/99]Survivalzeed's DLL Mod Loader[/url] into your [code]ShadowOfWar\x64\[/code] folder.
[*]Extract [code]sow_auto_parry.dll[/code] into [code]ShadowOfWar\x64\plugins\[/code].
[*]Start the game. Both Auto Perfect Parry and Auto Dodge are active automatically!
[*]Optional: Press [b]HOME[/b] (or [b]F11[/b]) in-game to open the settings window and tweak timing or switch between Full Auto / Assist Only.
[/list]

[size=4][b]Troubleshooting[/b][/size]
[list]
[*][b]Custom keybinds / controller layout:[/b] Open the menu ([b]HOME[/b]), expand [i]Advanced / Custom Keybind Remapping[/i], click [b]Learn Counter[/b] or [b]Learn Dodge[/b], tap your button within 4 seconds, and click the detected hex ID. Click [b]Save Settings[/b].
[*][b]Regular counter instead of Fatal Counter:[/b] Slide [i]Counter Timing (% of window)[/i] slightly up or down around [b]45%[/b] (e.g. 42% to 52%) depending on your framerate and difficulty.
[*][b]Logs:[/b] Diagnostic logs are written to [code]ShadowOfWar\x64\plugins\sow_auto_parry.log[/code].
[/list]

[size=4][b]Changelog[/b][/size]
[b]v1.1.0[/b]
[list]
[*][b]Fixed Keyboard & Mouse Auto Parry out of the box:[/b] Added default KB+M Counter ID [code]133[/code] ([code]0x85[/code]) alongside controller ID [code]108[/code] ([code]0x6C[/code]) so both Keyboard & Mouse and Controller users get Auto Perfect Parry + Auto Dodge immediately without manual remapping (thanks to [b]vexed10[/b] for confirming ID 133!).
[*][b]Added Non-Steam / GOG build compatibility:[/b] Removed hardcoded Steam-only call and RIP-relative displacements from the AOB signatures and resolved [code]FireActionPressed[/code] / [code]FireActionReleased[/code] dynamically.
[/list]

[b]v1.0.0[/b]
[list]
[*]Initial standalone release: Auto Perfect Parry (45% default), Auto Dodge, Full Auto / Assist Only / Off modes, native game-thread [code]FireActionPressed[/code] / [code]FireActionReleased[/code] dispatcher, Learn Button detector, compact DX11 ImGui overlay ([b]HOME[/b] / [b]F11[/b]), and headless TOML mode.
[/list]
