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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::scanner::{AobPattern, scan_slice};

    #[test]
    fn all_catalog_patterns_parse_and_dispatch_offsets_resolve() {
        for spec in SIGNATURE_CATALOG {
            assert!(
                AobPattern::parse(spec.pattern).is_ok(),
                "invalid pattern for {}",
                spec.id
            );
        }

        // Exact bytes from ShadowOfWar.exe RVA 0x00439C5D..0x00439C8E.
        let dispatch_bytes: &[u8] = &[
            0x84, 0xC0, 0x74, 0x0F, 0x44, 0x8B, 0xC5, 0x8B, 0xD7, 0x48, 0x8B, 0xCB,
            0xE8, 0x36, 0x00, 0x00, 0x00, // +12: call 0x00439CA4 (FireActionPressed)
            0xEB, 0x1E, 0x48, 0x8D, 0x4E, 0x19,
            0xE8, 0x67, 0xC3, 0xD4, 0xFF,
            0x84, 0xC0, 0x75, 0x0D, 0x44, 0x8B, 0xC5, 0x8B, 0xD7, 0x48, 0x8B, 0xCB,
            0xE8, 0xEA, 0x03, 0x00, 0x00, // +40: call 0x0043A074 (FireActionReleased)
            0xC6, 0x46, 0x19, 0x00,
        ];

        let spec = find_spec("input_dispatch_callback").unwrap();
        let pat = AobPattern::parse(spec.pattern).unwrap();
        let hits = scan_slice(dispatch_bytes, &pat);
        assert_eq!(hits, vec![0]);

        let base_rva: isize = 0x0043_9C5D;
        assert_eq!(dispatch_bytes[12], 0xE8);
        let disp_pressed = i32::from_le_bytes(dispatch_bytes[13..17].try_into().unwrap()) as isize;
        assert_eq!((base_rva + 12 + 5 + disp_pressed) as usize, 0x0043_9CA4);

        assert_eq!(dispatch_bytes[40], 0xE8);
        let disp_released = i32::from_le_bytes(dispatch_bytes[41..45].try_into().unwrap()) as isize;
        assert_eq!((base_rva + 40 + 5 + disp_released) as usize, 0x0043_A074);
    }
}
