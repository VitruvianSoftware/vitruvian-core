// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! The macOS calls behind the crate's functions: raw `extern "C"` FFI, no
//! framework crates. Nothing here opens a dialog unless its name says it
//! asks (`*_prompting`, `*_request`, `ae_permission(_, true)`).

use std::ffi::{c_char, c_void, CString, OsString};
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;

type CFTypeRef = *const c_void;
type CFStringRef = *const c_void;
type CFDictionaryRef = *const c_void;
type CFAllocatorRef = *const c_void;

const CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;

/// Opaque: only their addresses are passed on.
#[repr(C)]
struct CFDictionaryKeyCallBacks {
    _private: [u8; 0],
}
#[repr(C)]
struct CFDictionaryValueCallBacks {
    _private: [u8; 0],
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithCString(
        alloc: CFAllocatorRef,
        c_str: *const c_char,
        encoding: u32,
    ) -> CFStringRef;
    fn CFDictionaryCreate(
        alloc: CFAllocatorRef,
        keys: *const *const c_void,
        values: *const *const c_void,
        num_values: isize,
        key_callbacks: *const CFDictionaryKeyCallBacks,
        value_callbacks: *const CFDictionaryValueCallBacks,
    ) -> CFDictionaryRef;
    fn CFRelease(cf: CFTypeRef);
    static kCFTypeDictionaryKeyCallBacks: CFDictionaryKeyCallBacks;
    static kCFTypeDictionaryValueCallBacks: CFDictionaryValueCallBacks;
    static kCFBooleanTrue: CFTypeRef;
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    // Both return the C `Boolean` (an `unsigned char`), not C99 `bool`, so
    // they are declared as `u8` and read with `!= 0`: declaring them `bool`
    // would make any byte other than 0 or 1 undefined behaviour in Rust.
    // (The CoreGraphics calls below do return C99 `bool`.)
    fn AXIsProcessTrusted() -> u8;
    fn AXIsProcessTrustedWithOptions(options: CFDictionaryRef) -> u8;
    static kAXTrustedCheckOptionPrompt: CFStringRef;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

/// `AEDesc`. The Apple Event headers pack their structs to 2 bytes
/// (`#pragma pack(push, 2)` in AEDataModel.h), so the handle sits at offset
/// 4, not 8.
#[repr(C, packed(2))]
struct AEDesc {
    descriptor_type: u32,
    data_handle: *mut c_void,
}

const TYPE_APPLICATION_BUNDLE_ID: u32 = u32::from_be_bytes(*b"bund");
const TYPE_WILD_CARD: u32 = u32::from_be_bytes(*b"****");

#[link(name = "CoreServices", kind = "framework")]
unsafe extern "C" {
    fn AECreateDesc(
        type_code: u32,
        data_ptr: *const c_void,
        data_size: isize,
        result: *mut AEDesc,
    ) -> i16;
    fn AEDisposeDesc(desc: *mut AEDesc) -> i16;
    fn AEDeterminePermissionToAutomateTarget(
        target: *const AEDesc,
        event_class: u32,
        event_id: u32,
        ask_user_if_needed: u8,
    ) -> i32;
}

// In libSystem; no header declares it.
unsafe extern "C" {
    fn responsibility_get_pid_responsible_for_pid(pid: libc::pid_t) -> libc::pid_t;
}

/// `int TCCAccessPreflight(CFStringRef service, CFDictionaryRef options)`.
type Preflight = unsafe extern "C" fn(CFStringRef, CFDictionaryRef) -> i32;

/// TCC's private `TCCAccessPreflight`, looked up once. `None` if the
/// framework or the symbol is missing.
fn preflight_fn() -> Option<Preflight> {
    static F: OnceLock<Option<Preflight>> = OnceLock::new();
    *F.get_or_init(|| {
        // SAFETY: dlopen and dlsym with NUL-terminated literals. The handle
        // is never closed, so the function stays loaded.
        unsafe {
            let h = libc::dlopen(
                c"/System/Library/PrivateFrameworks/TCC.framework/TCC".as_ptr(),
                libc::RTLD_LAZY | libc::RTLD_LOCAL,
            );
            if h.is_null() {
                return None;
            }
            let sym = libc::dlsym(h, c"TCCAccessPreflight".as_ptr());
            if sym.is_null() {
                return None;
            }
            Some(std::mem::transmute::<*mut c_void, Preflight>(sym))
        }
    })
}

/// `TCCAccessPreflight(service, NULL)`: no dialog. `None` if it cannot be
/// called.
pub(crate) fn tcc_preflight(service: &str) -> Option<i32> {
    let f = preflight_fn()?;
    let name = CString::new(service).ok()?;
    // SAFETY: a CFString made from a NUL-terminated string, released after
    // the call; NULL options are what TCC's own callers pass.
    unsafe {
        let s = CFStringCreateWithCString(null(), name.as_ptr(), CF_STRING_ENCODING_UTF8);
        if s.is_null() {
            return None;
        }
        let code = f(s, null());
        CFRelease(s);
        Some(code)
    }
}

pub(crate) fn ax_trusted() -> bool {
    // SAFETY: no arguments; it only reads.
    unsafe { AXIsProcessTrusted() != 0 }
}

/// `AXIsProcessTrustedWithOptions({kAXTrustedCheckOptionPrompt: true})`:
/// shows macOS's Accessibility prompt if this process is not trusted.
pub(crate) fn ax_trusted_prompting() -> bool {
    // SAFETY: a one-entry dictionary of CF constants, released after use.
    unsafe {
        let keys = [kAXTrustedCheckOptionPrompt];
        let values = [kCFBooleanTrue];
        let options = CFDictionaryCreate(
            null(),
            keys.as_ptr(),
            values.as_ptr(),
            1,
            &raw const kCFTypeDictionaryKeyCallBacks,
            &raw const kCFTypeDictionaryValueCallBacks,
        );
        if options.is_null() {
            return ax_trusted();
        }
        let trusted = AXIsProcessTrustedWithOptions(options) != 0;
        CFRelease(options);
        trusted
    }
}

pub(crate) fn screen_capture_preflight() -> bool {
    // SAFETY: no arguments; it only reads.
    unsafe { CGPreflightScreenCaptureAccess() }
}

pub(crate) fn screen_capture_request() -> bool {
    // SAFETY: no arguments.
    unsafe { CGRequestScreenCaptureAccess() }
}

/// `AEDeterminePermissionToAutomateTarget` for the app with this bundle id,
/// for any event. With `ask`, macOS shows its dialog if it never asked and
/// this blocks until it is answered. `None` if the target cannot be named.
pub(crate) fn ae_permission(bundle_id: &str, ask: bool) -> Option<i32> {
    if bundle_id.is_empty() || bundle_id.contains('\0') {
        return None;
    }
    let mut desc = AEDesc {
        descriptor_type: 0,
        data_handle: null_mut(),
    };
    // SAFETY: AECreateDesc copies `len` bytes from the string into `desc`,
    // which is disposed of after the one call that reads it.
    unsafe {
        let err = AECreateDesc(
            TYPE_APPLICATION_BUNDLE_ID,
            bundle_id.as_ptr().cast(),
            bundle_id.len() as isize,
            &mut desc,
        );
        if err != 0 {
            return None;
        }
        let code = AEDeterminePermissionToAutomateTarget(
            &desc,
            TYPE_WILD_CARD,
            TYPE_WILD_CARD,
            u8::from(ask),
        );
        AEDisposeDesc(&mut desc);
        Some(code)
    }
}

/// The path of the program responsible for this process.
pub(crate) fn responsible_path() -> Option<PathBuf> {
    // SAFETY: plain pid lookups.
    let pid = unsafe { responsibility_get_pid_responsible_for_pid(libc::getpid()) };
    if pid <= 0 {
        return None;
    }
    let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: the buffer is as long as the size passed.
    let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    if n <= 0 {
        return None;
    }
    buf.truncate(n as usize);
    Some(PathBuf::from(OsString::from_vec(buf)))
}
