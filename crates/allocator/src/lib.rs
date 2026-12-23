#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[path = "jemalloc.rs"]
mod installed;
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
#[path = "mimalloc.rs"]
mod installed;

pub use installed::release_thread_frees;

pub fn tune() {
    #[cfg(target_os = "linux")]
    let _ = rustix::thread::disable_transparent_huge_pages(true);
    installed::tune();
}
