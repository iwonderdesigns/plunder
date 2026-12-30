//! macOS pilot for the two reviewed synchronous workers only.
//! Apple's named profile API is deprecated. Do not use this as the basis
//! for enabling third-party code. There is no unconfined fallback.
use std::{
    ffi::{c_char, c_int},
    io, ptr,
};

// sandbox.h exports the profile as a NUL-terminated char array, not a
// pointer variable. libSystem re-exports these symbols on macOS.
unsafe extern "C" {
    static kSBXProfilePureComputation: c_char;
    fn sandbox_init(profile: *const c_char, flags: u64, error: *mut *mut c_char) -> c_int;
    fn sandbox_free_error(error: *mut c_char);
}

pub(super) fn confine() -> io::Result<()> {
    const SANDBOX_NAMED: u64 = 1;
    let mut error = ptr::null_mut();
    // SAFETY: The system supplies the static profile. The output pointer
    // lives through the call and only the framework frees its diagnostic.
    let status = unsafe {
        let result = sandbox_init(
            &raw const kSBXProfilePureComputation,
            SANDBOX_NAMED,
            &mut error,
        );
        if !error.is_null() {
            sandbox_free_error(error);
        }
        result
    };
    if status != 0 {
        return Err(io::Error::other("Could not confine plugin worker"));
    }
    Ok(())
}
