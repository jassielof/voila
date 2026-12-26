use std::ffi::{c_char, CString};
use std::slice;
use typst_syntax::{SyntaxKind, SyntaxNode};

/// Returns the static version string of the bundled typst-syntax FFI bridge.
#[no_mangle]
pub extern "C" fn typst_syntax_ffi_version() -> *const c_char {
    c"0.1.0".as_ptr()
}

/// Parses UTF-8 Typst source into a lossless CST serialized as compact JSON.
///
/// - `ptr` / `len`: UTF-8 bytes of the Typst source (need not be NUL-terminated).
/// - `is_code`: `false` for standard markup mode (`typst_syntax::parse`),
///              `true` for code mode (`typst_syntax::parse_code`).
///
/// The returned NUL-terminated UTF-8 JSON string must be freed with `typst_syntax_free_string`.
/// Returns NULL if the input is invalid UTF-8 or allocation fails.
#[no_mangle]
pub unsafe extern "C" fn typst_syntax_parse(
    ptr: *const u8,
    len: usize,
    is_code: bool,
) -> *mut c_char {
    let bytes = if ptr.is_null() || len == 0 {
        &[]
    } else {
        unsafe { slice::from_raw_parts(ptr, len) }
    };

    let Ok(source) = std::str::from_utf8(bytes) else {
        return std::ptr::null_mut();
    };

    let root = if is_code {
        typst_syntax::parse_code(source)
    } else {
        typst_syntax::parse(source)
    };

    let mut json = String::with_capacity(source.len().saturating_mul(4).max(256));
    write_node_json(&root, source, 0, &mut json);

    match CString::new(json) {
        Ok(cstr) => cstr.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

/// Frees a string previously returned by `typst_syntax_parse`.
#[no_mangle]
pub unsafe extern "C" fn typst_syntax_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        unsafe {
            let _ = CString::from_raw(ptr);
        }
    }
}

fn write_node_json(node: &SyntaxNode, source: &str, start: usize, out: &mut String) {
    let end = start + node.len();
    out.push_str("{\"k\":");
    write_json_string(&format!("{:?}", node.kind()), out);
    out.push_str(",\"s\":");
    out.push_str(&start.to_string());
    out.push_str(",\"e\":");
    out.push_str(&end.to_string());

    if node.kind() == SyntaxKind::Error {
        out.push_str(",\"err\":\"syntax error\"");
    }

    let children = node.children();
    if children.len() == 0 {
        out.push_str(",\"t\":");
        let slice = source.get(start..end).unwrap_or("");
        write_json_string(slice, out);
    } else {
        out.push_str(",\"c\":[");
        let mut cursor = start;
        for (idx, child) in children.enumerate() {
            if idx > 0 {
                out.push(',');
            }
            write_node_json(child, source, cursor, out);
            cursor += child.len();
        }
        out.push(']');
    }

    out.push('}');
}

fn write_json_string(value: &str, out: &mut String) {
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\x08' => out.push_str("\\b"),
            '\x0C' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}
