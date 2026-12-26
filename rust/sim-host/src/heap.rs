//! Memory that was freed and is still kept by the allocator, handed back to the system.
//!
//! Opening a run of all of Navarro holds twice what the run needs once it is open. Without this the app keeps
//! those 300 MiB to the end. It changes nothing in a run.

/// Hand back what can be. Takes some milliseconds, in which others may have to wait for memory: for moments when
/// nobody notices.
pub fn give_back() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // Sound: it takes no pointers, and any thread may call it at any time.
    unsafe {
        unsafe extern "C" {
            fn malloc_trim(keep: usize) -> i32;
        }
        malloc_trim(0);
    }
    #[cfg(target_os = "android")]
    // Sound: `mallopt` has had this signature since it came with Android 8, and says 0 to what it does not know.
    // It is looked up since the app also runs on Android 7, where there is none.
    unsafe {
        use std::ffi::{c_char, c_int, c_void};
        unsafe extern "C" {
            fn dlsym(of: *mut c_void, name: *const c_char) -> *mut c_void;
        }
        const M_PURGE: c_int = -101; // from Android 9 on
        const M_PURGE_ALL: c_int = -104; // from Android 14 on: also what is slow to hand back
        let f = dlsym(std::ptr::null_mut(), c"mallopt".as_ptr());
        if !f.is_null() {
            let mallopt: extern "C" fn(c_int, c_int) -> c_int = std::mem::transmute(f);
            if mallopt(M_PURGE_ALL, 0) == 0 {
                mallopt(M_PURGE, 0);
            }
        }
    }
}
