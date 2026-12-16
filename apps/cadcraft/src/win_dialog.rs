//! Windows file dialogs through `GetOpenFileNameW` / `GetSaveFileNameW` with `OFN_NOVALIDATE`.
//!
//! rfd shows the modern `IFileDialog` on Windows, which checks the chosen file (access, sharing
//! violations, a test file for Save) before it answers. In folders guarded by security software
//! those checks fail and the dialog refuses a file the app could open or save. The legacy dialog
//! with `OFN_NOVALIDATE` does none of that: it returns the name as chosen, and opening or writing
//! the file is left to the app, which reports its own error.
//!
//! The only module of the app that allows `unsafe` (the app's `[lints]` in `Cargo.toml` denies it
//! everywhere else): the Win32 calls below cannot be made without it. No new dependency; the few
//! functions and the one struct are declared here.
#![allow(unsafe_code)]

use std::ffi::c_void;

/// What to show: an Open or a Save dialog and where it starts.
pub struct Request<'a> {
    /// Save instead of Open.
    pub save: bool,
    /// The suggested file name of a Save dialog.
    pub file_name: &'a str,
    /// The folder to start in; empty for the system's choice.
    pub directory: &'a str,
    /// The file types offered, as (label, extensions); `"*"` matches every file. The first one is
    /// selected.
    pub filters: &'a [(&'static str, Vec<&'static str>)],
}

const OFN_OVERWRITEPROMPT: u32 = 0x0000_0002;
const OFN_HIDEREADONLY: u32 = 0x0000_0004;
const OFN_NOCHANGEDIR: u32 = 0x0000_0008;
/// The flag this module exists for: no validation of the chosen file name.
const OFN_NOVALIDATE: u32 = 0x0000_0100;
const OFN_EXPLORER: u32 = 0x0008_0000;
/// Save only: the dialog does not create a test file in the chosen folder, which security
/// software can refuse even where the real save would be allowed.
const OFN_NOTESTFILECREATE: u32 = 0x0001_0000;

/// Room for the longest path Windows allows (32,767 characters) and its terminator.
const PATH_BUFFER: usize = 32_768;

/// `OPENFILENAMEW` of commdlg.h, field for field.
#[repr(C)]
struct OpenFileNameW {
    struct_size: u32,
    owner: *mut c_void,
    instance: *mut c_void,
    filter: *const u16,
    custom_filter: *mut u16,
    max_custom_filter: u32,
    filter_index: u32,
    file: *mut u16,
    max_file: u32,
    file_title: *mut u16,
    max_file_title: u32,
    initial_dir: *const u16,
    title: *const u16,
    flags: u32,
    file_offset: u16,
    file_extension: u16,
    default_extension: *const u16,
    custom_data: isize,
    hook: *mut c_void,
    template_name: *const u16,
    reserved: *mut c_void,
    reserved_dword: u32,
    flags_ex: u32,
}

#[cfg_attr(windows, link(name = "comdlg32"))]
#[cfg_attr(windows, link(name = "user32"))]
unsafe extern "system" {
    fn GetOpenFileNameW(dialog: *mut OpenFileNameW) -> i32;
    fn GetSaveFileNameW(dialog: *mut OpenFileNameW) -> i32;
    fn CommDlgExtendedError() -> u32;
    fn GetActiveWindow() -> *mut c_void;
}

/// Shows the dialog and returns the chosen path, or `None` when it is cancelled or cannot be
/// shown. Blocks until the dialog closes, like rfd's blocking dialogs.
pub fn pick(request: &Request<'_>) -> Option<String> {
    let filter = filter_spec(request.filters);
    let directory = wide(request.directory);
    let mut file = file_buffer(request.file_name);
    let mut dialog = OpenFileNameW {
        struct_size: std::mem::size_of::<OpenFileNameW>() as u32,
        owner: std::ptr::null_mut(),
        instance: std::ptr::null_mut(),
        filter: filter.as_ptr(),
        custom_filter: std::ptr::null_mut(),
        max_custom_filter: 0,
        filter_index: 1,
        file: file.as_mut_ptr(),
        max_file: file.len() as u32,
        file_title: std::ptr::null_mut(),
        max_file_title: 0,
        initial_dir: if request.directory.is_empty() { std::ptr::null() } else { directory.as_ptr() },
        title: std::ptr::null(),
        flags: flags(request.save),
        file_offset: 0,
        file_extension: 0,
        default_extension: std::ptr::null(),
        custom_data: 0,
        hook: std::ptr::null_mut(),
        template_name: std::ptr::null(),
        reserved: std::ptr::null_mut(),
        reserved_dword: 0,
        flags_ex: 0,
    };
    // SAFETY: takes no arguments and returns this thread's active window, or null when it has
    // none; a null owner is accepted by the dialog.
    dialog.owner = unsafe { GetActiveWindow() };
    // SAFETY: `dialog` is a fully initialised OPENFILENAMEW whose `struct_size` is its size; its
    // `filter`, `file` (of `max_file` UTF-16 units) and `initial_dir` point into the buffers above,
    // which outlive the call; every other pointer is null, which the API allows.
    let chosen = unsafe { if request.save { GetSaveFileNameW(&mut dialog) } else { GetOpenFileNameW(&mut dialog) } };
    if chosen == 0 {
        // SAFETY: reads the calling thread's last dialog error; no arguments.
        let code = unsafe { CommDlgExtendedError() };
        // 0 is a cancelled dialog; anything else is a dialog that could not be shown.
        if code != 0 {
            log::warn!("file dialog: error {code:#x}");
        }
        return None;
    }
    let path = path_from_buffer(&file);
    (!path.is_empty()).then(|| with_filter_extension(path, request, dialog.filter_index))
}

/// The dialog's flags: a single path, the current folder left alone (the app resolves relative
/// paths against it), no validation of the name and, for Save, no test file.
fn flags(save: bool) -> u32 {
    let flags = OFN_EXPLORER | OFN_HIDEREADONLY | OFN_NOCHANGEDIR | OFN_NOVALIDATE;
    if save { flags | OFN_OVERWRITEPROMPT | OFN_NOTESTFILECREATE } else { flags }
}

/// `s` as UTF-16 with a terminating zero.
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// The buffer the dialog writes the path to, holding `name` to start with.
fn file_buffer(name: &str) -> Vec<u16> {
    let mut buffer = vec![0u16; PATH_BUFFER];
    for (slot, unit) in buffer.iter_mut().zip(name.encode_utf16().take(PATH_BUFFER - 1)) {
        *slot = unit;
    }
    buffer
}

/// The path in `buffer`, which ends at the first zero.
fn path_from_buffer(buffer: &[u16]) -> String {
    let end = buffer.iter().position(|&unit| unit == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

/// The filter list the dialog wants: `label\0*.a;*.b\0` per type and a closing `\0`.
fn filter_spec(filters: &[(&str, Vec<&str>)]) -> Vec<u16> {
    let mut spec = String::new();
    for (label, extensions) in filters {
        let patterns: Vec<String> = extensions.iter().map(|e| if *e == "*" { "*.*".to_string() } else { format!("*.{e}") }).collect();
        spec.push_str(&label.replace('\0', " "));
        spec.push('\0');
        spec.push_str(&patterns.join(";"));
        spec.push('\0');
    }
    spec.push('\0');
    spec.encode_utf16().collect()
}

/// A Save name typed without an extension gets the one of the file type selected in the dialog
/// (`filter_index`, counted from 1), as rfd's dialog did. Open paths and names with an extension
/// stay as chosen.
fn with_filter_extension(path: String, request: &Request<'_>, filter_index: u32) -> String {
    if !request.save || std::path::Path::new(&path).extension().is_some() {
        return path;
    }
    let selected = usize::try_from(filter_index).ok().and_then(|i| i.checked_sub(1)).and_then(|i| request.filters.get(i));
    match selected.and_then(|(_, extensions)| extensions.first()) {
        Some(extension) if *extension != "*" => format!("{path}.{extension}"),
        _ => path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request<'a>(save: bool, filters: &'a [(&'static str, Vec<&'static str>)]) -> Request<'a> {
        Request { save, file_name: "", directory: "", filters }
    }

    #[test]
    fn dialog_does_not_validate_the_name() {
        assert_ne!(flags(false) & OFN_NOVALIDATE, 0);
        assert_ne!(flags(true) & OFN_NOVALIDATE, 0);
        assert_ne!(flags(true) & OFN_OVERWRITEPROMPT, 0);
        assert_eq!(flags(false) & OFN_OVERWRITEPROMPT, 0);
        assert_ne!(flags(true) & OFN_NOTESTFILECREATE, 0);
        assert_eq!(flags(false) & OFN_NOTESTFILECREATE, 0);
    }

    #[test]
    fn filter_list_pairs_labels_with_patterns_and_ends_twice() {
        let filters = [("Drawings", vec!["dwg", "dxf"]), ("All files", vec!["*"])];
        let spec = String::from_utf16(&filter_spec(&filters)).unwrap();
        assert_eq!(spec, "Drawings\0*.dwg;*.dxf\0All files\0*.*\0\0");
    }

    #[test]
    fn path_stops_at_the_first_zero() {
        let mut buffer = file_buffer("plan.dxf");
        assert_eq!(path_from_buffer(&buffer), "plan.dxf");
        buffer[3] = 0;
        assert_eq!(path_from_buffer(&buffer), "pla");
    }

    #[test]
    fn long_names_leave_room_for_the_terminator() {
        let buffer = file_buffer(&"a".repeat(PATH_BUFFER * 2));
        assert_eq!(buffer.len(), PATH_BUFFER);
        assert_eq!(buffer[PATH_BUFFER - 1], 0);
    }

    #[test]
    fn save_without_extension_takes_the_selected_type() {
        let filters = [("DXF", vec!["dxf"]), ("DWG", vec!["dwg"]), ("All", vec!["*"])];
        let save = request(true, &filters);
        assert_eq!(with_filter_extension("C:\\a\\plan".into(), &save, 2), "C:\\a\\plan.dwg");
        assert_eq!(with_filter_extension("C:\\a\\plan.svg".into(), &save, 2), "C:\\a\\plan.svg");
        assert_eq!(with_filter_extension("C:\\a\\plan".into(), &save, 3), "C:\\a\\plan");
        assert_eq!(with_filter_extension("C:\\a\\plan".into(), &save, 0), "C:\\a\\plan");
        assert_eq!(with_filter_extension("C:\\a\\plan".into(), &request(false, &filters), 1), "C:\\a\\plan");
    }
}
