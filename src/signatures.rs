#[derive(Debug, Clone, Copy)]
pub struct SignatureSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub pattern: &'static str,
    pub patch_offset: usize,
}

/// Minimal AOB signature catalog required by Auto Perfect Parry & Auto Dodge (Steam v1.21 / v1.0.8874.0).
pub const SIGNATURE_CATALOG: &[SignatureSpec] = &[
    SignatureSpec {
        id: "parry_window_open_hook",
        name: "Enemy ParryWindowOpen Hook",
        pattern: "E8 8B 80 4F 01 41 C6 86 78 06 00 00 01 49 8B 9E",
        patch_offset: 0x05,
    },
    SignatureSpec {
        id: "counter_prompt_hook",
        name: "StartCounterPrompt Hook",
        pattern: "48 8B 0D 81 91 21 02 41 BA 02 00 00 00 48 8B 81 88 08 00 00 48 85 C0 74 2D 8A 90 80 38 00 00",
        patch_offset: 0x00,
    },
    SignatureSpec {
        id: "combat_input_down",
        name: "PlayerInput::IsActionDown",
        pattern: "80 79 78 00 75 03 32 C0 C3 48 8B 41 68 48 2B 41 60 48 C1 F8 05",
        patch_offset: 0x00,
    },
    SignatureSpec {
        id: "fire_action_pressed",
        name: "PlayerInput::FireActionPressed",
        pattern: "48 89 5C 24 10 48 89 7C 24 18 55 48 8B EC 48 83 EC 30 8A 81 48 01 00 00 8B FA 83 65 FC 00 48 8B D9 48 83 C1 78 66 89 7D F0 88 45 F8 44 89 45 F4 E8 ?? ?? ?? ?? 84 C0 0F 84 8F 00 00 00 48 8D 8B 88 00 00 00 E8 0F 07 00 00",
        patch_offset: 0x00,
    },
    SignatureSpec {
        id: "fire_action_released",
        name: "PlayerInput::FireActionReleased",
        pattern: "48 89 5C 24 10 48 89 7C 24 18 55 48 8B EC 48 83 EC 30 8A 81 48 01 00 00 8B FA 83 65 FC 00 48 8B D9 48 83 C1 78 66 89 7D F0 88 45 F8 44 89 45 F4 E8 ?? ?? ?? ?? 84 C0 0F 84 8F 00 00 00 48 8D 8B 88 00 00 00 E8 3F 03 00 00",
        patch_offset: 0x00,
    },
    SignatureSpec {
        id: "get_local_player",
        name: "LocalPlayer Global Accessor",
        pattern: "48 8B 05 ?? ?? ?? ?? 48 8B 80 C8 0A 00 00 C3",
        patch_offset: 0x00,
    },
];

pub fn find_spec(id: &str) -> Option<&'static SignatureSpec> {
    SIGNATURE_CATALOG.iter().find(|s| s.id == id)
}
