//! Windows side of "Open with": the Shell's association handlers for the file's extension
//! (the same list Explorer's "Open with" submenu shows) and `SHOpenWithDialog`.
//!
//! COM in C# terms: `IEnumAssocHandlers` is an `IEnumerable<IAssocHandler>`; the `windows`
//! crate wraps each interface pointer in a ref-counted Rust value that calls `Release` on
//! drop, like an RCW. COM must be initialised on the calling thread (`CoInitializeEx`),
//! which [`Com`] does for the helper thread these functions run on.
#![allow(
    unsafe_code,
    reason = "Shell COM calls; every block carries a SAFETY comment"
)]

use std::path::Path;

use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoTaskMemFree,
    CoUninitialize, IDataObject,
};
use windows::Win32::UI::Shell::{
    ASSOC_FILTER_RECOMMENDED, ASSOCF_INIT_IGNOREUNKNOWN, ASSOCSTR_EXECUTABLE, AssocQueryStringW,
    BHID_DataObject, IAssocHandler, IShellItem, OAIF_EXEC, OAIF_HIDE_REGISTRATION, OPENASINFO,
    SHAssocEnumHandlers, SHCreateItemFromParsingName, SHOpenWithDialog,
};
use windows::core::{HSTRING, PCWSTR, PWSTR};

use super::{App, AppList, OpenWithError};

/// COM for the current thread, uninitialised on drop (only if this call initialised it).
pub(crate) struct Com(bool);

impl Com {
    pub(crate) fn init() -> Self {
        // SAFETY: plain call with no pointers; balanced by CoUninitialize in Drop when it
        // succeeded (S_OK or S_FALSE). RPC_E_CHANGED_MODE means COM was already set up
        // differently on this thread, which is fine for our use.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        Self(hr.is_ok())
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: balances the successful CoInitializeEx above, on the same thread.
            unsafe { CoUninitialize() };
        }
    }
}

/// Takes ownership of a shell-allocated string and frees it.
fn take_string(value: windows::core::Result<PWSTR>) -> Option<String> {
    let ptr = value.ok()?;
    if ptr.is_null() {
        return None;
    }
    // SAFETY: the shell returned a valid NUL-terminated UTF-16 string, allocated with
    // CoTaskMemAlloc, which we own and free right after copying it.
    let text = unsafe { ptr.to_string() }.ok();
    // SAFETY: see above; the pointer is not used after this.
    unsafe { CoTaskMemFree(Some(ptr.0.cast_const().cast())) };
    text
}

fn extension(file: &Path) -> Option<HSTRING> {
    let ext = file.extension()?.to_str()?;
    Some(HSTRING::from(format!(".{ext}")))
}

/// All recommended handlers for the extension, with their IDs (program path).
fn handlers(file: &Path) -> Vec<(String, String, IAssocHandler)> {
    let Some(ext) = extension(file) else {
        return Vec::new();
    };
    // SAFETY: `ext` is a valid NUL-terminated wide string for the duration of the call.
    let Ok(list) = (unsafe { SHAssocEnumHandlers(&ext, ASSOC_FILTER_RECOMMENDED) }) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    loop {
        let mut slot = [None];
        let mut fetched = 0_u32;
        // SAFETY: one-element output buffer and a valid out-pointer for the count.
        let result = unsafe { list.Next(&mut slot, Some(&raw mut fetched)) };
        if result.is_err() || fetched == 0 {
            break;
        }
        let [Some(handler)] = slot else { break };
        // SAFETY: `handler` is a live COM object; both calls return owned strings.
        let id = take_string(unsafe { handler.GetName() });
        // SAFETY: as above.
        let name = take_string(unsafe { handler.GetUIName() });
        if let (Some(id), Some(name)) = (id, name) {
            let ours = Path::new(&id)
                .file_stem()
                .is_some_and(|s| s.eq_ignore_ascii_case("kinora"));
            if !ours {
                out.push((id, name, handler));
            }
        }
        if out.len() > 40 {
            break;
        }
    }
    out
}

/// The default program for the extension (path to its executable).
fn default_program(file: &Path) -> Option<String> {
    let ext = extension(file)?;
    let mut buffer = vec![0_u16; 1024];
    let mut len = u32::try_from(buffer.len()).ok()?;
    // SAFETY: `buffer` holds `len` u16s and outlives the call; the strings are valid.
    let hr = unsafe {
        AssocQueryStringW(
            ASSOCF_INIT_IGNOREUNKNOWN,
            ASSOCSTR_EXECUTABLE,
            &ext,
            PCWSTR::null(),
            Some(PWSTR(buffer.as_mut_ptr())),
            &raw mut len,
        )
    };
    if hr.is_err() {
        return None;
    }
    let end = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
    String::from_utf16(buffer.get(..end)?).ok()
}

pub(super) fn apps_for(file: &Path) -> AppList {
    let _com = Com::init();
    let default_exe = default_program(file);
    let mut apps: Vec<App> = handlers(file)
        .into_iter()
        .map(|(id, name, _)| App { id, name })
        .collect();
    let default = default_exe.and_then(|exe| {
        apps.iter()
            .find(|a| a.id.eq_ignore_ascii_case(&exe))
            .map(|a| a.id.clone())
    });
    if let Some(id) = &default
        && let Some(at) = apps.iter().position(|a| &a.id == id)
    {
        let app = apps.remove(at);
        apps.insert(0, app);
    }
    AppList {
        apps,
        default,
        can_choose_other: true,
    }
}

pub(super) fn launch(id: &str, file: &Path) -> Result<(), OpenWithError> {
    let _com = Com::init();
    let shell = |e: windows::core::Error| OpenWithError::Shell(e.message());
    let (_, _, handler) = handlers(file)
        .into_iter()
        .find(|(h, _, _)| h == id)
        .ok_or(OpenWithError::NotInstalled)?;
    let path = HSTRING::from(file.as_os_str());
    // SAFETY: valid wide path string; no bind context.
    let item: IShellItem = unsafe { SHCreateItemFromParsingName(&path, None) }.map_err(shell)?;
    // SAFETY: `item` is live; BHID_DataObject is a static GUID.
    let data: IDataObject = unsafe { item.BindToHandler(None, &BHID_DataObject) }.map_err(shell)?;
    tracing::info!(app = id, "open with");
    // SAFETY: both COM objects are live for the call.
    unsafe { handler.Invoke(&data) }.map_err(shell)
}

pub(super) fn choose_other(file: &Path, parent: Option<u64>) -> Result<(), OpenWithError> {
    let _com = Com::init();
    let path = HSTRING::from(file.as_os_str());
    let info = OPENASINFO {
        pcszFile: PCWSTR(path.as_ptr()),
        pcszClass: PCWSTR::null(),
        oaifInFlags: OAIF_EXEC | OAIF_HIDE_REGISTRATION,
    };
    let hwnd = parent
        .and_then(|h| usize::try_from(h).ok())
        .map(|h| windows::Win32::Foundation::HWND(std::ptr::with_exposed_provenance_mut(h)));
    // SAFETY: `info` and the string it points to live for the whole (modal) call.
    unsafe { SHOpenWithDialog(hwnd, &raw const info) }
        .map_err(|e| OpenWithError::Shell(e.message()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_files_have_handlers() {
        // Every Windows installation can open .txt (Notepad).
        let list = apps_for(Path::new(r"C:\Windows\win.ini"));
        assert!(!list.apps.is_empty(), "{list:?}");
    }
}
