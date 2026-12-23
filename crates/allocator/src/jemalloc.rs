use std::ffi::c_char;
use std::ptr;

use tikv_jemallocator::Jemalloc;

#[global_allocator]
static ALLOCATOR: Jemalloc = Jemalloc;

#[repr(transparent)]
pub struct Options(*const c_char);

// SAFETY: the pointer is to a string literal nothing ever writes to.
unsafe impl Sync for Options {}

// SAFETY: jemalloc reads its options from the symbol of this name, a pointer to a string that ends in a null byte.
#[unsafe(export_name = "_rjem_malloc_conf")]
pub static OPTIONS: Options = Options(c"narenas:1,tcache_max:4096,dirty_decay_ms:1000,muzzy_decay_ms:0".as_ptr());

pub fn release_thread_frees() {
    for command in [c"thread.tcache.flush", c"arena.0.purge"] {
        // SAFETY: both commands take no value and return none, so every pointer but the name may be null.
        unsafe { tikv_jemalloc_sys::mallctl(command.as_ptr(), ptr::null_mut(), ptr::null_mut(), ptr::null_mut(), 0) };
    }
}

pub fn tune() {}
