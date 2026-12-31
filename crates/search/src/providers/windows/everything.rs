//! Everything 1.4-compatible Unicode IPC. The protocol uses 32-bit HWNDs
//! and byte offsets on both architectures. No DLL or helper is loaded.
//! https://www.voidtools.com/support/everything/sdk/ipc_c_example/

use super::{Results, local};
use std::cell::Cell;
use std::ffi::OsString;
use std::hash::{BuildHasher, RandomState};
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, FindWindowW, GetWindowThreadProcessId,
    HWND_MESSAGE, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_NOREMOVE, PeekMessageW,
    QS_SENDMESSAGE, RegisterClassW, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_COPYDATA, WNDCLASSW,
};
use windows::core::{PCWSTR, PWSTR, w};

#[cfg(test)]
mod tests;

const CLASS: PCWSTR = w!("RTools.Everything.SearchReply");
const QUERY_W: usize = 2;
const MAX_BYTES: usize = 2 * 1024 * 1024;

thread_local! {
    // One invisible message-only window per disposable query worker.
    static REPLY: Cell<Option<Vec<u8>>> = const { Cell::new(None) };
    static EXPECTED: Cell<u32> = const { Cell::new(0) };
}

pub(super) fn running() -> bool {
    target().is_some_and(expected_process)
}

fn target() -> Option<HWND> {
    [
        w!("EVERYTHING_TASKBAR_NOTIFICATION"),
        w!("EVERYTHING_TASKBAR_NOTIFICATION_(1.5a)"),
    ]
    .into_iter()
    // SAFETY: FindWindowW reads a static class string and no title.
    .find_map(|class| unsafe { FindWindowW(class, None).ok() })
}

fn expected_process(window: HWND) -> bool {
    // SAFETY: Open a query-only handle, return before use on any failure,
    // and close the handle regardless of the image name query outcome.
    unsafe {
        let mut pid = 0;
        if GetWindowThreadProcessId(window, Some(&mut pid)) == 0 {
            return false;
        }
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut image = [0u16; 1024];
        let mut size = image.len() as u32;
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(image.as_mut_ptr()),
            &mut size,
        );
        let _ = CloseHandle(process);
        if result.is_err() {
            return false;
        }
        let image = OsString::from_wide(&image[..size as usize]);
        Path::new(&image).file_name().is_some_and(|name| {
            name.eq_ignore_ascii_case("Everything.exe")
                || name.eq_ignore_ascii_case("Everything64.exe")
        })
    }
}

pub(super) fn search(term: &str, limit: usize) -> Results {
    let server = target()?;
    if !expected_process(server) {
        return None;
    }
    let reply = Window::create()?;
    send(server, reply.0, term, limit)?;
    parse(&receive(reply.0)?, limit)
}

struct Window(HWND);

impl Window {
    fn create() -> Option<Self> {
        static REGISTERED: OnceLock<bool> = OnceLock::new();
        // SAFETY: The module and static class live for the process lifetime.
        // HWND_MESSAGE creates no visible window. No borrowed data is retained.
        unsafe {
            let module = GetModuleHandleW(None).ok()?.into();
            if !REGISTERED.get_or_init(|| {
                RegisterClassW(&WNDCLASSW {
                    hInstance: module,
                    lpszClassName: CLASS,
                    lpfnWndProc: Some(procedure),
                    ..Default::default()
                }) != 0
            }) {
                return None;
            }
            CreateWindowExW(
                Default::default(),
                CLASS,
                None,
                Default::default(),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                Some(module),
                None,
            )
            .ok()
            .map(Self)
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: Dropped by the thread that created this message-only window.
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: WM_COPYDATA is marshalled by Windows. Validate the header
    // and copy the bounded payload before its lifetime ends on return.
    unsafe {
        if msg != WM_COPYDATA {
            return DefWindowProcW(hwnd, msg, w, l);
        }
        if EXPECTED.get() != 0
            && let Some(packet) = (l.0 as *const COPYDATASTRUCT).as_ref()
            && packet.dwData == EXPECTED.get() as usize
            && (28..=MAX_BYTES).contains(&(packet.cbData as usize))
            && !packet.lpData.is_null()
        {
            let bytes = std::slice::from_raw_parts(packet.lpData.cast(), packet.cbData as usize);
            EXPECTED.set(0);
            REPLY.set(Some(bytes.to_vec()));
            return LRESULT(1);
        }
    }
    LRESULT(0)
}

fn request(reply: HWND, term: &str, limit: usize) -> Vec<u8> {
    // Quoted, literal filename substring. The caller rejects double quotes,
    // wildcards, paths and field separators before invoking either provider.
    // Correlate one reply even if Windows has recycled a previous HWND.
    let id = (RandomState::new().hash_one(reply.0 as usize) as u32 & 0x7fff_ffff).max(1);
    EXPECTED.set(id);
    let header = [reply.0 as u32, id, 0, 0, limit as u32];
    let query = format!("\"{term}\"\0");
    header
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .chain(query.encode_utf16().flat_map(u16::to_le_bytes))
        .collect()
}

fn send(server: HWND, reply: HWND, term: &str, limit: usize) -> Option<()> {
    let mut bytes = request(reply, term, limit);
    let packet = COPYDATASTRUCT {
        dwData: QUERY_W,
        cbData: bytes.len() as u32,
        lpData: bytes.as_mut_ptr().cast(),
    };
    let mut accepted = 0;
    // SAFETY: Cross-process WM_COPYDATA copies the payload synchronously,
    // while packet, bytes and the reply window are alive.
    let sent = unsafe {
        SendMessageTimeoutW(
            server,
            WM_COPYDATA,
            WPARAM(reply.0 as usize),
            LPARAM(&packet as *const _ as isize),
            SMTO_ABORTIFHUNG,
            100,
            Some(&mut accepted),
        )
    };
    (sent.0 != 0 && accepted != 0).then_some(())
}

fn receive(reply: HWND) -> Option<Vec<u8>> {
    let until = Instant::now() + Duration::from_millis(200);
    loop {
        if let Some(bytes) = REPLY.take() {
            return Some(bytes);
        }
        let left = until.checked_duration_since(Instant::now())?;
        // SAFETY: PeekMessage dispatches nonqueued sent messages to procedure
        // on this worker only. Wait for new sends instead of busy polling.
        unsafe {
            let event = MsgWaitForMultipleObjectsEx(
                None,
                left.as_millis() as u32 + 1,
                QS_SENDMESSAGE,
                MWMO_INPUTAVAILABLE,
            );
            if event != WAIT_OBJECT_0 {
                return None;
            }
            let _ = PeekMessageW(&mut MSG::default(), Some(reply), 0, 0, PM_NOREMOVE);
        }
    }
}

fn parse(data: &[u8], limit: usize) -> Results {
    const HEADER: usize = 28;
    const ITEM: usize = 12;
    let word = |offset: usize| -> Option<usize> {
        Some(u32::from_le_bytes(data.get(offset..offset + 4)?.try_into().ok()?) as usize)
    };
    if data.len() < HEADER || data.len() > MAX_BYTES || !data.len().is_multiple_of(2) {
        return None;
    }
    let count = word(20)?;
    if count > limit || count > super::MAX_RESULTS {
        return None;
    }
    let strings = HEADER + count * ITEM;
    let text = |at: usize| -> Option<OsString> {
        let offset = word(at)?;
        if offset < strings || !offset.is_multiple_of(2) {
            return None;
        }
        let mut wide = Vec::new();
        for &pair in data.get(offset..)?.as_chunks::<2>().0.iter().take(32_768) {
            match u16::from_le_bytes(pair) {
                0 => return Some(OsString::from_wide(&wide)),
                unit => wide.push(unit),
            }
        }
        None
    };
    let mut results = Vec::with_capacity(count);
    for i in 0..count {
        let item = HEADER + ITEM * i;
        if word(item)? & 2 != 0 {
            continue; // Drive roots are not file results.
        }
        let name = text(item + 4)?;
        if Path::new(&name).file_name() != Some(name.as_os_str()) {
            continue;
        }
        let mut folder = text(item + 8)?;
        if matches!(folder.as_encoded_bytes(), [letter, b':'] if letter.is_ascii_alphabetic()) {
            folder.push(r"\");
        }
        let path = PathBuf::from(folder).join(name);
        if local(&path) {
            results.push(path);
        }
    }
    Some(results)
}
