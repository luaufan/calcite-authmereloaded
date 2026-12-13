use libmimalloc_sys::{mi_option_set, mi_option_t};
use mimalloc::MiMalloc;

#[global_allocator]
static ALLOCATOR: MiMalloc = MiMalloc;

const PURGE_DELAY: mi_option_t = 15;
const PAGE_FULL_RETAIN: mi_option_t = 36;
const PURGE_DELAY_MS: std::ffi::c_long = 100;

pub fn release_thread_frees() {
    // SAFETY: mi_collect takes no pointers; it gathers the calling thread's heap and purges free arena pages, which any thread may do at any time.
    unsafe { libmimalloc_sys::mi_collect(true) }
}

pub fn tune() {
    #[cfg(target_os = "linux")]
    let _ = rustix::thread::disable_transparent_huge_pages(true);
    // SAFETY: mimalloc's options are plain integers it reads on every use; this runs first in main, before any other thread exists, as mi_option_set requires.
    unsafe {
        mi_option_set(PURGE_DELAY, PURGE_DELAY_MS);
        mi_option_set(PAGE_FULL_RETAIN, 0);
    }
}
