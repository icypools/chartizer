//! The Swift apps' direct C calls: a symbol's short name, asked for on every redraw, and `cz_swift_call`, the JSON
//! functions of swift_call.rs.

use crate::swift_call;
use serde_json::Value;
use std::ffi::{c_char, CStr, CString};
use std::panic::catch_unwind;

fn text<'a>(p: *const c_char) -> &'a str {
    if p.is_null() { "" } else { unsafe { CStr::from_ptr(p) }.to_str().unwrap_or("") }
}

fn string_out(s: &str) -> *mut c_char {
    CString::new(s.replace('\0', "")).map(CString::into_raw).unwrap_or(std::ptr::null_mut())
}

// MARK: - Symbols

/// A symbol's short name (free with cz_free).
#[no_mangle]
pub extern "C" fn cz_symbol_name(raw: *const c_char) -> *mut c_char {
    catch_unwind(|| string_out(&chartizer_core::symbols::display(text(raw)))).unwrap_or(std::ptr::null_mut())
}

// MARK: - Data

/// The Swift bridge's JSON functions (`{"fn":"swift.<name>", …}`, swift_call.rs) on their own, so the apps don't link
/// the rest of `cz_call` (charts, data feeds, AI control) and the linker can leave it out.
#[no_mangle]
pub extern "C" fn cz_swift_call(json: *const c_char) -> *mut c_char {
    let v = serde_json::from_str::<Value>(text(json)).unwrap_or_default();
    string_out(&swift_call::call(&v).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbol_names() {
        let sym = CString::new("NASDAQ:AAPL").unwrap();
        let s = cz_symbol_name(sym.as_ptr());
        assert_eq!(unsafe { CStr::from_ptr(s) }.to_str().unwrap(), "AAPL");
        crate::cz_free(s);
    }
}
