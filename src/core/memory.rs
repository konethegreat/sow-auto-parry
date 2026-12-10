use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE,
    PAGE_EXECUTE_WRITECOPY, PAGE_GUARD, PAGE_NOACCESS, PAGE_READONLY, PAGE_READWRITE,
    PAGE_WRITECOPY, VirtualQuery,
};

const MIN_USER_ADDR: usize = 0x10000;
const MAX_USER_ADDR: usize = 0x0000_7FFF_FFFF_0000;

/// Checks whether the address range `[addr, addr + len)` is committed and readable without faulting.
pub fn is_readable(addr: usize, len: usize) -> bool {
    if len == 0 || addr < MIN_USER_ADDR || addr >= MAX_USER_ADDR {
        return false;
    }
    let Some(end) = addr.checked_add(len) else {
        return false;
    };
    if end > MAX_USER_ADDR {
        return false;
    }

    let mut cursor = addr;
    while cursor < end {
        let mut mbi: MEMORY_BASIC_INFORMATION = unsafe { zeroed() };
        let queried = unsafe {
            VirtualQuery(
                cursor as *const c_void,
                &mut mbi,
                size_of::<MEMORY_BASIC_INFORMATION>(),
            )
        };
        if queried == 0 || mbi.State != MEM_COMMIT {
            return false;
        }
        let prot = mbi.Protect;
        if (prot & (PAGE_GUARD | PAGE_NOACCESS)) != 0 {
            return false;
        }
        let readable = (prot
            & (PAGE_READONLY
                | PAGE_READWRITE
                | PAGE_WRITECOPY
                | PAGE_EXECUTE_READ
                | PAGE_EXECUTE_READWRITE
                | PAGE_EXECUTE_WRITECOPY))
            != 0;
        if !readable {
            return false;
        }
        let region_end = (mbi.BaseAddress as usize).saturating_add(mbi.RegionSize);
        if region_end <= cursor {
            return false;
        }
        cursor = region_end;
    }

    true
}

/// Checks whether the address range `[addr, addr + len)` is committed and writable without faulting.
pub fn is_writable(addr: usize, len: usize) -> bool {
    if len == 0 || addr < MIN_USER_ADDR || addr >= MAX_USER_ADDR {
        return false;
    }
    let Some(end) = addr.checked_add(len) else {
        return false;
    };
    if end > MAX_USER_ADDR {
        return false;
    }

    let mut cursor = addr;
    while cursor < end {
        let mut mbi: MEMORY_BASIC_INFORMATION = unsafe { zeroed() };
        let queried = unsafe {
            VirtualQuery(
                cursor as *const c_void,
                &mut mbi,
                size_of::<MEMORY_BASIC_INFORMATION>(),
            )
        };
        if queried == 0 || mbi.State != MEM_COMMIT {
            return false;
        }
        let prot = mbi.Protect;
        if (prot & (PAGE_GUARD | PAGE_NOACCESS)) != 0 {
            return false;
        }
        let writable = (prot
            & (PAGE_READWRITE | PAGE_WRITECOPY | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY))
            != 0;
        if !writable {
            return false;
        }
        let region_end = (mbi.BaseAddress as usize).saturating_add(mbi.RegionSize);
        if region_end <= cursor {
            return false;
        }
        cursor = region_end;
    }

    true
}

/// Safely reads a `Copy` value from `addr` after verifying page readability.
pub fn try_read<T: Copy>(addr: usize) -> Option<T> {
    if !is_readable(addr, size_of::<T>()) {
        return None;
    }
    Some(unsafe { (addr as *const T).read_unaligned() })
}

/// Safely writes a `Copy` value to `addr` after verifying page writability.
pub fn try_write<T: Copy>(addr: usize, value: T) -> bool {
    if !is_writable(addr, size_of::<T>()) {
        return false;
    }
    unsafe { (addr as *mut T).write_unaligned(value) };
    true
}

/// Safely resolves a multi-level pointer chain: `base -> *(base + o0) -> *(p1 + o1) ... + last`.
/// Returns the final target address (not dereferenced at the final offset).
pub fn resolve_pointer_chain(base: usize, offsets: &[usize]) -> Option<usize> {
    if offsets.is_empty() {
        return is_readable(base, size_of::<usize>()).then_some(base);
    }
    let mut current = base;
    for &offset in &offsets[..offsets.len() - 1] {
        let ptr_addr = current.checked_add(offset)?;
        current = try_read::<usize>(ptr_addr)?;
        if current < MIN_USER_ADDR || current >= MAX_USER_ADDR {
            return None;
        }
    }
    current.checked_add(*offsets.last()?)
}

/// Safely reads a null-terminated UTF-8/ASCII string up to `max_len` bytes.
pub fn try_read_cstr(addr: usize, max_len: usize) -> Option<String> {
    if max_len == 0 || !is_readable(addr, 1) {
        return None;
    }
    let mut out = Vec::with_capacity(max_len.min(64));
    for i in 0..max_len {
        let b = try_read::<u8>(addr.checked_add(i)?)?;
        if b == 0 {
            break;
        }
        out.push(b);
    }
    Some(String::from_utf8_lossy(&out).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_null_and_kernel_addresses() {
        assert!(!is_readable(0, 4));
        assert!(!is_writable(0x100, 4));
        assert!(try_read::<u32>(0).is_none());
        assert!(!try_write::<u32>(0, 42));
    }

    #[test]
    fn reads_writes_and_resolves_local_pointer_chain() {
        let mut leaf: u32 = 1234;
        let leaf_ptr = (&mut leaf as *mut u32) as usize;
        let ptr_to_leaf = (&leaf_ptr as *const usize) as usize;

        let resolved = resolve_pointer_chain(ptr_to_leaf, &[0, 0]).unwrap();
        assert_eq!(resolved, leaf_ptr);
        assert_eq!(try_read::<u32>(resolved), Some(1234));
        assert!(try_write::<u32>(resolved, 9999));
        assert_eq!(leaf, 9999);
    }

    #[test]
    fn reads_cstr_safely() {
        let bytes = b"Ratbag the Coward\0extra";
        let s = try_read_cstr(bytes.as_ptr() as usize, 64).unwrap();
        assert_eq!(s, "Ratbag the Coward");
    }
}
