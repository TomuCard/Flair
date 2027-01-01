//! Memory for the vault's session key: a page of its own that never goes to
//! the swap file, is left out of memory dumps, and is erased when dropped.
//!
//! This limits the traces left on the disk. It does not stop a program
//! running under the same account, which can read the memory of Flair.

use std::ptr::NonNull;

use zeroize::Zeroize;

/// Length of a key.
pub const KEY_LEN: usize = 32;

/// 32 bytes alone in a locked page.
pub struct LockedKey {
    page: NonNull<u8>,
    /// Length of the mapping, a whole number of pages.
    len: usize,
    locked: bool,
}

// SAFETY: the page belongs to this value alone and is only written while it
// is being made (`new`) or erased (`drop`): shared readers never see a write.
unsafe impl Send for LockedKey {}
// SAFETY: as above.
unsafe impl Sync for LockedKey {}

impl LockedKey {
    /// A page filled by `fill`. An unlocked page (limit of the system) is
    /// accepted, with a warning: the vault would be unusable otherwise.
    pub fn new<E>(
        fill: impl FnOnce(&mut [u8; KEY_LEN]) -> Result<(), E>,
    ) -> Result<Self, KeyError<E>> {
        let (page, len) = imp::allocate().ok_or(KeyError::Memory)?;
        let locked = imp::lock(page, len);
        if !locked {
            tracing::warn!("the vault key cannot be kept out of the swap file");
        }
        // From here on, dropping `key` erases and frees the page.
        let key = Self { page, len, locked };
        // SAFETY: the page is mapped, writable, aligned, zeroed, longer than
        // a key, and nothing else refers to it yet.
        let bytes = unsafe { &mut *key.page.as_ptr().cast::<[u8; KEY_LEN]>() };
        fill(bytes).map_err(KeyError::Fill)?;
        Ok(key)
    }

    pub fn bytes(&self) -> &[u8; KEY_LEN] {
        // SAFETY: mapped and initialized as long as `self` lives; never
        // written after `new`.
        unsafe { &*self.page.as_ptr().cast::<[u8; KEY_LEN]>() }
    }

    /// Kept out of the swap file.
    pub fn is_locked(&self) -> bool {
        self.locked
    }
}

impl Drop for LockedKey {
    fn drop(&mut self) {
        // SAFETY: mapped, and `&mut self`: nobody reads it any more.
        unsafe { &mut *self.page.as_ptr().cast::<[u8; KEY_LEN]>() }.zeroize();
        if self.locked {
            imp::unlock(self.page, self.len);
        }
        imp::free(self.page, self.len);
    }
}

/// Never shows the key.
impl std::fmt::Debug for LockedKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LockedKey([…])")
    }
}

#[derive(Debug, thiserror::Error)]
pub enum KeyError<E> {
    #[error("no memory for the key")]
    Memory,
    #[error("no key")]
    Fill(E),
}

/// No memory dump when Flair crashes: it would hold the opened vault. Called
/// when a vault is opened, once is enough.
///
/// Not `prctl(PR_SET_DUMPABLE, 0)`, stronger under Linux: it also makes
/// `/proc/<pid>/exe` unreadable, which the GNOME Shell extension reads to
/// know who calls it (`gnome_shell.rs`).
pub fn no_crash_dumps() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(imp::no_crash_dumps);
}

#[cfg(windows)]
mod imp {
    use std::ptr::NonNull;

    use windows::Win32::System::ErrorReporting::{WER_FAULT_REPORTING_FLAG_NOHEAP, WerSetFlags};
    use windows::Win32::System::Memory::{
        MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc, VirtualFree,
        VirtualLock, VirtualUnlock,
    };

    /// Smallest page of every Windows architecture.
    const PAGE: usize = 4096;

    pub fn allocate() -> Option<(NonNull<u8>, usize)> {
        // SAFETY: a new private mapping, no address asked for.
        let page = unsafe { VirtualAlloc(None, PAGE, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) };
        NonNull::new(page.cast()).map(|p| (p, PAGE))
    }

    pub fn lock(page: NonNull<u8>, len: usize) -> bool {
        // SAFETY: a mapping made by `allocate`.
        unsafe { VirtualLock(page.as_ptr().cast(), len) }.is_ok()
    }

    pub fn unlock(page: NonNull<u8>, len: usize) {
        // SAFETY: as for `lock`. A page already unlocked by the system is an
        // error without consequence.
        let _ = unsafe { VirtualUnlock(page.as_ptr().cast(), len) };
    }

    pub fn free(page: NonNull<u8>, _len: usize) {
        // SAFETY: made by `allocate`, not used after; the length must be 0
        // to release a whole mapping.
        let _ = unsafe { VirtualFree(page.as_ptr().cast(), 0, MEM_RELEASE) };
    }

    pub fn no_crash_dumps() {
        // SAFETY: a flag for this process, no pointers.
        if let Err(e) = unsafe { WerSetFlags(WER_FAULT_REPORTING_FLAG_NOHEAP) } {
            tracing::warn!(error = %e, "crash reports may hold the memory of Flair");
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::ptr::NonNull;

    pub fn allocate() -> Option<(NonNull<u8>, usize)> {
        // SAFETY: no arguments but a constant.
        let len = usize::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).ok()?;
        // SAFETY: a new private anonymous mapping, no address asked for.
        let page = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            )
        };
        if page == libc::MAP_FAILED {
            return None;
        }
        NonNull::new(page.cast()).map(|p| (p, len))
    }

    pub fn lock(page: NonNull<u8>, len: usize) -> bool {
        #[cfg(target_os = "linux")]
        // SAFETY: a mapping made by `allocate`. Left out of core dumps; not
        // copied into a child process.
        unsafe {
            libc::madvise(page.as_ptr().cast(), len, libc::MADV_DONTDUMP);
            libc::madvise(page.as_ptr().cast(), len, libc::MADV_DONTFORK);
        }
        // SAFETY: as above.
        unsafe { libc::mlock(page.as_ptr().cast(), len) == 0 }
    }

    pub fn unlock(page: NonNull<u8>, len: usize) {
        // SAFETY: as for `lock`.
        unsafe { libc::munlock(page.as_ptr().cast(), len) };
    }

    pub fn free(page: NonNull<u8>, len: usize) {
        // SAFETY: made by `allocate` with this length, not used after.
        unsafe { libc::munmap(page.as_ptr().cast(), len) };
    }

    pub fn no_crash_dumps() {
        let limit = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        // SAFETY: a valid struct, only read.
        if unsafe { libc::setrlimit(libc::RLIMIT_CORE, &raw const limit) } != 0 {
            tracing::warn!("core dumps may hold the memory of Flair");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filled(byte: u8) -> LockedKey {
        LockedKey::new(|b| {
            assert_eq!(b, &[0; KEY_LEN], "a new page is zeroed");
            b.fill(byte);
            Ok::<_, ()>(())
        })
        .unwrap()
    }

    #[test]
    fn keeps_the_key_and_hides_it() {
        let (a, b) = (filled(7), filled(9));
        assert_eq!(a.bytes(), &[7; KEY_LEN]);
        assert_eq!(b.bytes(), &[9; KEY_LEN]);
        assert_eq!(format!("{a:?}"), "LockedKey([…])");
        std::thread::spawn(move || assert_eq!(a.bytes(), &[7; KEY_LEN]))
            .join()
            .unwrap();
    }

    #[test]
    fn a_key_that_cannot_be_filled_is_an_error() {
        assert!(matches!(
            LockedKey::new(|_| Err("no randomness")),
            Err(KeyError::Fill("no randomness"))
        ));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_page_is_locked_and_out_of_dumps() {
        let key = filled(1);
        // A container may forbid locking memory: nothing to check then.
        if !key.is_locked() {
            return;
        }
        let address = key.page.as_ptr() as usize;
        let maps = std::fs::read_to_string("/proc/self/smaps").unwrap();
        // The system joins neighbouring mappings of the same kind.
        let holds_page = |line: &str| {
            let range = line.split(' ').next()?.split_once('-')?;
            let bound = |hex| usize::from_str_radix(hex, 16).ok();
            Some((bound(range.0)?..bound(range.1)?).contains(&address))
        };
        let mut lines = maps.lines().skip_while(|l| holds_page(l) != Some(true));
        let flags = lines.find(|l| l.starts_with("VmFlags:")).unwrap();
        assert!(flags.contains(" lo"), "locked: {flags}");
        assert!(flags.contains(" dd"), "not dumped: {flags}");
    }
}
