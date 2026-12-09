//! Executable memory for generated AArch64 code, written from Apple's public documentation of `MAP_JIT`,
//! `pthread_jit_write_protect_np` and `sys_icache_invalidate`. Apple Silicon only: a page mapped with `MAP_JIT` is
//! writable or executable for the calling thread, never both at once, and the instruction cache has to be told about
//! new code.

use std::ptr::NonNull;

extern "C" {
    fn pthread_jit_write_protect_np(enabled: libc::c_int);
    fn sys_icache_invalidate(start: *mut libc::c_void, len: libc::size_t);
}

/// A bump-allocated area of executable memory. Code is appended with [`CodeArea::append`] and never moved or freed
/// until the area is dropped, so a returned address stays valid for the area's life.
pub struct CodeArea {
    base: NonNull<u8>,
    size: usize,
    used: usize,
}

// The area is only written through `&mut self`, and the code in it is run by whoever holds the addresses.
unsafe impl Send for CodeArea {}

impl CodeArea {
    /// Maps `size` bytes (rounded up to whole pages). `None` when the system refuses.
    pub fn new(size: usize) -> Option<CodeArea> {
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
        let size = size.div_ceil(page) * page;
        // SAFETY: an anonymous private mapping; the result is checked.
        let p = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                size,
                libc::PROT_READ | libc::PROT_WRITE | libc::PROT_EXEC,
                libc::MAP_PRIVATE | libc::MAP_ANON | libc::MAP_JIT,
                -1,
                0,
            )
        };
        if p == libc::MAP_FAILED {
            return None;
        }
        Some(CodeArea {
            base: NonNull::new(p.cast())?,
            size,
            used: 0,
        })
    }

    /// Bytes still free.
    pub fn free(&self) -> usize {
        self.size - self.used
    }

    /// Copies `words` (AArch64 instructions) into the area and returns the address of the first. `None` when it
    /// does not fit.
    pub fn append(&mut self, words: &[u32]) -> Option<*const u8> {
        let len = words.len() * 4;
        if len > self.free() {
            return None;
        }
        // SAFETY: the range lies inside the mapping; write protection is off only around the copy, and the cache
        // is invalidated before the code can run.
        unsafe {
            let at = self.base.as_ptr().add(self.used);
            pthread_jit_write_protect_np(0);
            std::ptr::copy_nonoverlapping(words.as_ptr().cast::<u8>(), at, len);
            pthread_jit_write_protect_np(1);
            sys_icache_invalidate(at.cast(), len);
            self.used += len;
            Some(at)
        }
    }
}

impl Drop for CodeArea {
    fn drop(&mut self) {
        // SAFETY: the mapping made in `new`, unmapped once.
        unsafe { libc::munmap(self.base.as_ptr().cast(), self.size) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_code_runs() {
        let mut area = CodeArea::new(4096).expect("executable memory");
        // add w0, w0, #5 ; ret
        let f = area.append(&[0x1100_1400, 0xd65f_03c0]).unwrap();
        let f: extern "C" fn(u32) -> u32 = unsafe { std::mem::transmute(f) };
        assert_eq!(f(37), 42);
    }

    #[test]
    fn a_full_area_refuses() {
        // The page is 16 KiB here and 4 KiB elsewhere: ask the area.
        let mut area = CodeArea::new(4096).unwrap();
        let words = area.free() / 4;
        assert!(area.append(&vec![0xd65f_03c0; words + 1]).is_none());
        assert!(area.append(&vec![0xd65f_03c0; words]).is_some());
        assert!(area.append(&[0xd65f_03c0]).is_none());
    }
}
