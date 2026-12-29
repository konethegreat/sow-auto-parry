#[derive(Debug, Clone, Copy)]
pub struct SignatureSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub pattern: &'static str,
    pub patch_offset: usize,
}

/// Minimal build-agnostic AOB signature catalog (all rel32 displacements wildcarded for Steam + GOG / non-Steam).
pub const SIGNATURE_CATALOG: &[SignatureSpec] = &[
    SignatureSpec {
        id: "parry_window_open_hook",
        name: "Enemy ParryWindowOpen Hook",
        pattern: "E8 ?? ?? ?? ?? 41 C6 86 78 06 00 00 01 49 8B 9E",
        patch_offset: 0x05,
    },
    SignatureSpec {
        id: "counter_prompt_hook",
        name: "StartCounterPrompt Hook",
        pattern: "48 8B 0D ?? ?? ?? ?? 41 BA 02 00 00 00 48 8B 81 88 08 00 00 48 85 C0 74 2D 8A 90 80 38 00 00",
        patch_offset: 0x00,
    },
    SignatureSpec {
        id: "combat_input_down",
        name: "PlayerInput::IsActionDown",
        pattern: "80 79 78 00 75 03 32 C0 C3 48 8B 41 68 48 2B 41 60 48 C1 F8 05",
        patch_offset: 0x00,
    },
    SignatureSpec {
        id: "input_dispatch_callback",
        name: "PlayerInput Action Dispatch Site (resolves FireActionPressed + FireActionReleased)",
        pattern: "84 C0 74 0F 44 8B C5 8B D7 48 8B CB E8 ?? ?? ?? ?? EB 1E 48 8D 4E 19 E8 ?? ?? ?? ?? 84 C0 75 0D 44 8B C5 8B D7 48 8B CB E8 ?? ?? ?? ?? C6 46 19 00",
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
