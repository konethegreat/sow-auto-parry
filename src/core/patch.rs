use parking_lot::Mutex;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_FREE, MEM_RESERVE, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE_READWRITE,
    VirtualAlloc, VirtualProtect, VirtualQuery,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

const CAVE_SLOT_SIZE: usize = 0x1000;
const SLAB_SIZE: usize = 0x40000; // 256 KiB = 64 cave slots per slab

struct Slab {
    base: usize,
    size: usize,
    next_offset: usize,
}

static SLAB_ALLOCATOR: OnceLock<Mutex<Vec<Slab>>> = OnceLock::new();

fn slabs() -> &'static Mutex<Vec<Slab>> {
    SLAB_ALLOCATOR.get_or_init(|| Mutex::new(Vec::new()))
}

/// Pre-allocates a 256 KiB RWX slab near `near` so individual code caves never fail due to fragmentation.
pub fn warm_cave_slab(near: usize) -> Result<usize, String> {
    alloc_near_slot(near, CAVE_SLOT_SIZE)
}

/// A reversible in-place byte patch over executable memory.
#[derive(Debug)]
pub struct BytePatch {
    address: usize,
    original: Vec<u8>,
    patched: Vec<u8>,
    active: bool,
}

impl BytePatch {
    /// Creates a validated patch. Checks that `expected_original` matches live memory before storing.
    ///
    /// # Safety
    /// `address` must point to readable executable code of at least `patched.len()` bytes.
    pub unsafe fn new(
        address: usize,
        expected_original: &[u8],
        patched: Vec<u8>,
    ) -> Result<Self, String> {
        if expected_original.len() != patched.len() {
            return Err("BytePatch original and patched lengths must match".to_string());
        }
        let live = unsafe { std::slice::from_raw_parts(address as *const u8, patched.len()) };
        if live != expected_original {
            return Err(format!(
                "Opcode mismatch at 0x{address:X}: expected {:02X?}, found {:02X?}",
                expected_original, live
            ));
        }
        Ok(Self {
            address,
            original: expected_original.to_vec(),
            patched,
            active: false,
        })
    }

    pub fn address(&self) -> usize {
        self.address
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn enable(&mut self) -> Result<(), String> {
        if self.active {
            return Ok(());
        }
        unsafe { write_code(self.address, &self.patched)? };
        self.active = true;
        Ok(())
    }

    pub fn disable(&mut self) -> Result<(), String> {
        if !self.active {
            return Ok(());
        }
        unsafe { write_code(self.address, &self.original)? };
        self.active = false;
        Ok(())
    }
}

impl Drop for BytePatch {
    fn drop(&mut self) {
        let _ = self.disable();
    }
}

/// An executable near code cave (within +-2 GiB of the target) for 5-byte `E9 rel32` jumps.
#[derive(Debug)]
pub struct CodeCave {
    target: usize,
    cave_addr: usize,
    original_bytes: Vec<u8>,
    active: bool,
}

impl CodeCave {
    /// Allocates a near code cave slot and installs a `JMP rel32` (+ trailing NOPs) at `target`.
    /// `build_stub` receives `(cave_addr, return_addr)` and returns the x64 machine code to place in the cave.
    ///
    /// # Safety
    /// `target` must be a valid instruction boundary with at least `overwrite_len >= 5` bytes.
    pub unsafe fn install<F>(
        target: usize,
        overwrite_len: usize,
        expected_prefix: &[u8],
        build_stub: F,
    ) -> Result<Self, String>
    where
        F: FnOnce(usize, usize) -> Vec<u8>,
    {
        if overwrite_len < 5 {
            return Err("CodeCave overwrite_len must be at least 5 bytes".to_string());
        }
        let live = unsafe { std::slice::from_raw_parts(target as *const u8, overwrite_len) };
        if !live.starts_with(expected_prefix) {
            return Err(format!(
                "CodeCave opcode mismatch at 0x{target:X}: expected prefix {:02X?}, found {:02X?}",
                expected_prefix, live
            ));
        }
        let original_bytes = live.to_vec();

        let cave_addr = alloc_near_slot(target, CAVE_SLOT_SIZE)?;
        let return_addr = target + overwrite_len;
        let stub = build_stub(cave_addr, return_addr);
        if stub.len() > CAVE_SLOT_SIZE {
            return Err("Generated stub exceeds 4 KiB code cave slot".to_string());
        }

        let rel_jmp = encode_rel32_jmp(target, cave_addr)?;

        unsafe {
            std::ptr::copy_nonoverlapping(stub.as_ptr(), cave_addr as *mut u8, stub.len());
            FlushInstructionCache(GetCurrentProcess(), cave_addr as *const c_void, stub.len());
        }

        let mut detour = vec![0x90u8; overwrite_len];
        detour[..5].copy_from_slice(&rel_jmp);

        unsafe { write_code(target, &detour)? };

        Ok(Self {
            target,
            cave_addr,
            original_bytes,
            active: true,
        })
    }

    pub fn cave_addr(&self) -> usize {
        self.cave_addr
    }

    pub fn disable(&mut self) -> Result<(), String> {
        if !self.active {
            return Ok(());
        }
        unsafe { write_code(self.target, &self.original_bytes)? };
        self.active = false;
        Ok(())
    }
}

impl Drop for CodeCave {
    fn drop(&mut self) {
        let _ = self.disable();
    }
}

pub fn encode_rel32_jmp(from: usize, to: usize) -> Result<[u8; 5], String> {
    let diff = (to as isize) - ((from + 5) as isize);
    let rel = i32::try_from(diff)
        .map_err(|_| format!("Jump target 0x{to:X} is out of rel32 range from 0x{from:X}"))?;
    let bytes = rel.to_le_bytes();
    Ok([0xE9, bytes[0], bytes[1], bytes[2], bytes[3]])
}

/// Writes bytes into executable code memory using `VirtualProtect` and flushes the instruction cache.
///
/// # Safety
/// `address` must point to valid mapped memory of at least `bytes.len()` bytes.
pub unsafe fn write_code(address: usize, bytes: &[u8]) -> Result<(), String> {
    let mut old_protect = 0u32;
    let ok = unsafe {
        VirtualProtect(
            address as *const c_void,
            bytes.len(),
            PAGE_EXECUTE_READWRITE,
            &mut old_protect,
        )
    };
    if ok == 0 {
        return Err(format!("VirtualProtect(RWX) failed at 0x{address:X}"));
    }

    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), address as *mut u8, bytes.len());
        let mut _ignored = 0u32;
        VirtualProtect(
            address as *const c_void,
            bytes.len(),
            old_protect,
            &mut _ignored,
        );
        FlushInstructionCache(GetCurrentProcess(), address as *const c_void, bytes.len());
    }

    Ok(())
}

fn within_rel32(from: usize, to: usize) -> bool {
    let diff = (to as isize) - ((from + 5) as isize);
    i32::try_from(diff).is_ok()
}

fn alloc_near_slot(near: usize, slot_size: usize) -> Result<usize, String> {
    let mut guard = slabs().lock();
    for slab in guard.iter_mut() {
        if slab.next_offset + slot_size <= slab.size {
            let candidate = slab.base + slab.next_offset;
            if within_rel32(near, candidate) {
                slab.next_offset += slot_size;
                return Ok(candidate);
            }
        }
    }

    let slab_base = unsafe { alloc_near_region(near, SLAB_SIZE)? };
    guard.push(Slab {
        base: slab_base,
        size: SLAB_SIZE,
        next_offset: slot_size,
    });
    Ok(slab_base)
}

/// Walks Windows virtual memory regions cleanly via `VirtualQuery` (`mbi.BaseAddress + mbi.RegionSize`)
/// to find a `MEM_FREE` block within +-1.8 GiB of `near` and reserves/commits an RWX slab.
unsafe fn alloc_near_region(near: usize, size: usize) -> Result<usize, String> {
    let granularity = 0x10000usize;
    let max_delta = 0x7000_0000usize;
    let min_addr = near.saturating_sub(max_delta).max(0x10000);
    let max_addr = near.saturating_add(max_delta);

    // Search downward first (addresses just below 0x140000000 are typically wide-open free regions).
    let mut cursor = near & !(granularity - 1);
    while cursor > min_addr {
        let mut mbi: MEMORY_BASIC_INFORMATION = unsafe { zeroed() };
        let queried = unsafe {
            VirtualQuery(
                cursor as *const c_void,
                &mut mbi,
                size_of::<MEMORY_BASIC_INFORMATION>(),
            )
        };
        if queried == 0 {
            break;
        }
        let region_base = mbi.BaseAddress as usize;
        if mbi.State == MEM_FREE && mbi.RegionSize >= size {
            let region_end = region_base.saturating_add(mbi.RegionSize);
            let effective_end = region_end.min(max_addr);
            let mut try_addr = effective_end.saturating_sub(size) & !(granularity - 1);
            if try_addr < region_base {
                try_addr = (region_base + granularity - 1) & !(granularity - 1);
            }
            if try_addr >= region_base
                && try_addr.saturating_add(size) <= region_end
                && within_rel32(near, try_addr)
            {
                let ptr = unsafe {
                    VirtualAlloc(
                        try_addr as *const c_void,
                        size,
                        MEM_COMMIT | MEM_RESERVE,
                        PAGE_EXECUTE_READWRITE,
                    )
                };
                if !ptr.is_null() {
                    return Ok(ptr as usize);
                }
            }
        }
        if region_base <= min_addr || region_base < granularity {
            break;
        }
        cursor = region_base - granularity;
    }

    // Search upward using exact region sizes.
    let mut cursor = near & !(granularity - 1);
    while cursor < max_addr {
        let mut mbi: MEMORY_BASIC_INFORMATION = unsafe { zeroed() };
        let queried = unsafe {
            VirtualQuery(
                cursor as *const c_void,
                &mut mbi,
                size_of::<MEMORY_BASIC_INFORMATION>(),
            )
        };
        if queried == 0 || mbi.RegionSize == 0 {
            break;
        }
        let region_base = mbi.BaseAddress as usize;
        let region_end = region_base.saturating_add(mbi.RegionSize);
        if mbi.State == MEM_FREE {
            let aligned = (region_base + granularity - 1) & !(granularity - 1);
            if aligned.saturating_add(size) <= region_end && within_rel32(near, aligned) {
                let ptr = unsafe {
                    VirtualAlloc(
                        aligned as *const c_void,
                        size,
                        MEM_COMMIT | MEM_RESERVE,
                        PAGE_EXECUTE_READWRITE,
                    )
                };
                if !ptr.is_null() {
                    return Ok(ptr as usize);
                }
            }
        }
        if region_end <= cursor {
            break;
        }
        cursor = region_end;
    }

    let last_err = unsafe { GetLastError() };
    Err(format!(
        "Failed to allocate near code cave around 0x{near:X} (last_err={last_err})"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_relative_jump_correctly() {
        let jmp = encode_rel32_jmp(0x1000, 0x1020).unwrap();
        assert_eq!(jmp, [0xE9, 0x1B, 0x00, 0x00, 0x00]);

        let back = encode_rel32_jmp(0x1020, 0x1000).unwrap();
        assert_eq!(back, [0xE9, 0xDB, 0xFF, 0xFF, 0xFF]);
    }

    #[test]
    fn rejects_out_of_range_jump() {
        let res = encode_rel32_jmp(0x1000, 0x2_0000_0000);
        assert!(res.is_err());
    }

    #[test]
    fn byte_patch_applies_and_restores_in_local_buffer() {
        let mut buf = [0x74u8, 0x3B, 0x48, 0x8B];
        let addr = buf.as_mut_ptr() as usize;
        let mut patch = unsafe { BytePatch::new(addr, &[0x74], vec![0xEB]) }.unwrap();
        patch.enable().unwrap();
        assert_eq!(buf[0], 0xEB);
        patch.disable().unwrap();
        assert_eq!(buf[0], 0x74);
    }

    #[test]
    fn near_slab_allocates_multiple_slots() {
        let anchor = (near_slab_allocates_multiple_slots as *const () as usize) & !0xFFFF;
        let a = alloc_near_slot(anchor, CAVE_SLOT_SIZE).unwrap();
        let b = alloc_near_slot(anchor, CAVE_SLOT_SIZE).unwrap();
        // Tests run in parallel against the shared slab arena, so the two slots are
        // not necessarily adjacent; they must be distinct, aligned, and in rel32 range.
        assert_ne!(a, b, "anchor=0x{anchor:X}, a=0x{a:X}, b=0x{b:X}");
        assert_eq!(a % CAVE_SLOT_SIZE, 0);
        assert_eq!(b % CAVE_SLOT_SIZE, 0);
        assert!(within_rel32(anchor, a));
        assert!(within_rel32(anchor, b));
    }

    #[test]
    fn code_cave_installs_restores_and_reinstalls() {
        let anchor = (code_cave_installs_restores_and_reinstalls as *const () as usize) & !0xFFFF;
        let target_buf = alloc_near_slot(anchor, CAVE_SLOT_SIZE).unwrap();
        let orig = [0xF3u8, 0x0F, 0x10, 0x80, 0x2C, 0x04, 0x00, 0x00];
        unsafe {
            std::ptr::copy_nonoverlapping(orig.as_ptr(), target_buf as *mut u8, orig.len());
        }

        let mut cave = unsafe {
            CodeCave::install(target_buf, 8, &orig[..4], |cave_addr, ret_addr| {
                let mut stub = orig.to_vec();
                stub.extend_from_slice(&encode_rel32_jmp(cave_addr + stub.len(), ret_addr).unwrap());
                stub
            })
            .unwrap()
        };
        let patched = unsafe { std::slice::from_raw_parts(target_buf as *const u8, 8) };
        assert_eq!(patched[0], 0xE9);
        assert_eq!(&patched[5..8], &[0x90, 0x90, 0x90]);

        cave.disable().unwrap();
        let restored = unsafe { std::slice::from_raw_parts(target_buf as *const u8, 8) };
        assert_eq!(restored, &orig);

        let cave2 = unsafe {
            CodeCave::install(target_buf, 8, &orig[..4], |cave_addr, ret_addr| {
                let mut stub = orig.to_vec();
                stub.extend_from_slice(&encode_rel32_jmp(cave_addr + stub.len(), ret_addr).unwrap());
                stub
            })
            .unwrap()
        };
        drop(cave2);
        let restored_after_drop = unsafe { std::slice::from_raw_parts(target_buf as *const u8, 8) };
        assert_eq!(restored_after_drop, &orig);
    }
}
