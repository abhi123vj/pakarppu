//! Giving unused memory back to the system.

/// The allocator keeps freed memory for later use, which would be most of what
/// the hidden application holds. Takes up to a few milliseconds.
#[cfg(target_env = "gnu")]
pub fn release() {
    unsafe extern "C" {
        fn malloc_trim(pad: usize) -> std::ffi::c_int;
    }
    // SAFETY: This is the signature in glibc's malloc.h. The function has no
    // preconditions and may be called from any thread.
    unsafe {
        malloc_trim(0);
    }
}

/// Other C libraries have no such function.
#[cfg(not(target_env = "gnu"))]
pub fn release() {}
