use std::mem::{size_of, zeroed};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::ProcessStatus::{GetModuleInformation, MODULEINFO};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

/// A parsed Array-of-Bytes pattern where `None` matches any byte (`??` or `**`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AobPattern {
    pub raw: String,
    pub bytes: Vec<Option<u8>>,
}

impl AobPattern {
    pub fn parse(pattern: &str) -> Result<Self, String> {
        let mut bytes = Vec::new();
        for token in pattern.split_whitespace() {
            if token == "??" || token == "**" || token == "?" {
                bytes.push(None);
            } else if token.len() > 2 && token.chars().all(|c| c == '*' || c == '?') {
                if token.len() % 2 != 0 {
                    return Err(format!("Odd wildcard length in token '{token}'"));
                }
                for _ in 0..(token.len() / 2) {
                    bytes.push(None);
                }
            } else if token.len() == 2 {
                let b = u8::from_str_radix(token, 16)
                    .map_err(|e| format!("Invalid hex byte '{token}': {e}"))?;
                bytes.push(Some(b));
            } else if token.len() % 2 == 0 {
                // Support packed hex runs such as "0F85" or "8801" from CE tables.
                for chunk in token.as_bytes().chunks_exact(2) {
                    let s = std::str::from_utf8(chunk)
                        .map_err(|e| format!("UTF-8 error in token '{token}': {e}"))?;
                    if s == "??" || s == "**" {
                        bytes.push(None);
                    } else {
                        let b = u8::from_str_radix(s, 16)
                            .map_err(|e| format!("Invalid hex byte '{s}' in '{token}': {e}"))?;
                        bytes.push(Some(b));
                    }
                }
            } else {
                return Err(format!("Invalid AOB token '{token}'"));
            }
        }
        if bytes.is_empty() {
            return Err("Empty AOB pattern".to_string());
        }
        Ok(Self {
            raw: pattern.to_string(),
            bytes,
        })
    }

    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }
}

/// Scans `haystack` for all offsets matching `pattern`.
pub fn scan_slice(haystack: &[u8], pattern: &AobPattern) -> Vec<usize> {
    let plen = pattern.bytes.len();
    if plen == 0 || haystack.len() < plen {
        return Vec::new();
    }

    // Anchor on the first concrete byte for fast skip-ahead.
    let first_concrete = pattern
        .bytes
        .iter()
        .enumerate()
        .find_map(|(i, b)| b.map(|v| (i, v)));

    let last_start = haystack.len() - plen;
    let mut matches = Vec::new();

    match first_concrete {
        Some((anchor_idx, anchor_val)) => {
            let mut pos = 0usize;
            while pos <= last_start {
                let search_slice = &haystack[pos + anchor_idx..=last_start + anchor_idx];
                let Some(rel) = search_slice.iter().position(|&b| b == anchor_val) else {
                    break;
                };
                let candidate = pos + rel;
                if matches_at(haystack, candidate, &pattern.bytes) {
                    matches.push(candidate);
                }
                pos = candidate + 1;
            }
        }
        None => {
            for i in 0..=last_start {
                matches.push(i);
            }
        }
    }

    matches
}

#[inline]
fn matches_at(haystack: &[u8], offset: usize, pat: &[Option<u8>]) -> bool {
    for (i, expected) in pat.iter().enumerate() {
        if let Some(b) = expected {
            if haystack[offset + i] != *b {
                return false;
            }
        }
    }
    true
}

#[derive(Debug, Clone, Copy)]
pub struct ModuleRegion {
    pub base: usize,
    pub size: usize,
}

impl ModuleRegion {
    /// Returns the base address and image size of the host process main executable.
    pub fn main_executable() -> Result<Self, String> {
        unsafe {
            let handle = GetModuleHandleW(std::ptr::null());
            if handle.is_null() {
                return Err("GetModuleHandleW(null) returned null".to_string());
            }
            let mut info: MODULEINFO = zeroed();
            let ok = GetModuleInformation(
                GetCurrentProcess(),
                handle,
                &mut info,
                size_of::<MODULEINFO>() as u32,
            );
            if ok == 0 {
                return Err("GetModuleInformation failed".to_string());
            }
            Ok(Self {
                base: info.lpBaseOfDll as usize,
                size: info.SizeOfImage as usize,
            })
        }
    }

    /// Scans the loaded main module image for a unique AOB match.
    ///
    /// # Safety
    /// Caller must ensure `self` represents a valid mapped PE image in the current process.
    pub unsafe fn scan_unique(&self, pattern_str: &str) -> Result<usize, String> {
        let pattern = AobPattern::parse(pattern_str)?;
        let slice = unsafe { std::slice::from_raw_parts(self.base as *const u8, self.size) };
        let hits = scan_slice(slice, &pattern);
        match hits.len() {
            0 => Err(format!("Pattern not found: {pattern_str}")),
            1 => Ok(self.base + hits[0]),
            n => Err(format!(
                "Pattern ambiguous ({n} matches): {pattern_str}"
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ce_and_standard_wildcards() {
        let p = AobPattern::parse("E8 ******** 45 89 51 20 ?? 0F85").unwrap();
        assert_eq!(
            p.bytes,
            vec![
                Some(0xE8),
                None,
                None,
                None,
                None,
                Some(0x45),
                Some(0x89),
                Some(0x51),
                Some(0x20),
                None,
                Some(0x0F),
                Some(0x85),
            ]
        );
    }

    #[test]
    fn scans_unique_and_multiple_matches() {
        let data = [
            0x90, 0x48, 0x8B, 0x51, 0x08, 0x33, 0xC0, 0x90, 0x48, 0x8B, 0x99, 0x08, 0x33, 0xC0,
        ];
        let pat = AobPattern::parse("48 8B ?? 08 33 C0").unwrap();
        assert_eq!(scan_slice(&data, &pat), vec![1, 8]);

        let exact = AobPattern::parse("48 8B 51 08 33 C0").unwrap();
        assert_eq!(scan_slice(&data, &exact), vec![1]);
    }
}
