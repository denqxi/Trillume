//! Hiding the Windows taskbar, and making sure it always comes back.
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, HWND, LPARAM},
        System::Threading::{
            CREATE_NO_WINDOW, CreateProcessW, DeleteProcThreadAttributeList,
            EXTENDED_STARTUPINFO_PRESENT, INFINITE, InitializeProcThreadAttributeList,
            LPPROC_THREAD_ATTRIBUTE_LIST, OpenProcess, PROC_THREAD_ATTRIBUTE_PARENT_PROCESS,
            PROCESS_CREATE_PROCESS, PROCESS_INFORMATION, PROCESS_SYNCHRONIZE, STARTUPINFOEXW,
            TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
        },
        UI::{
            Shell::{ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA, SHAppBarMessage},
            WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId, IsWindowVisible, SW_HIDE, SW_SHOWNA, ShowWindow},
        },
    },
    core::{PWSTR, w},
};

const GUARD: &str = "--restore-taskbar";

fn bar() -> Option<HWND> {
    unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.ok()
}

fn message(message: u32, state: isize) -> isize {
    let mut data = APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: bar().unwrap_or_default(),
        lParam: LPARAM(state),
        ..Default::default()
    };
    unsafe { SHAppBarMessage(message, &mut data) as isize }
}

/// The taskbar's own auto-hide setting, to put back later.
pub fn state() -> isize {
    message(ABM_GETSTATE, 0)
}

/// Hide it if it shows. Cheap to repeat, since Explorer brings it back when it restarts.
pub fn keep_hidden() {
    let Some(bar) = bar() else { return };
    if unsafe { IsWindowVisible(bar) }.as_bool() {
        // Auto-hide gives its strip of screen back to other windows.
        message(ABM_SETSTATE, ABS_AUTOHIDE as isize);
        let _ = unsafe { ShowWindow(bar, SW_HIDE) };
    }
}

pub fn restore(before: isize) {
    if let Some(bar) = bar() {
        let _ = unsafe { ShowWindow(bar, SW_SHOWNA) };
    }
    message(ABM_SETSTATE, before);
}

/// A second copy of this program that only waits for this one to end, however it ends,
/// and then restores the taskbar.
pub struct Guard(OwnedHandle);

impl Guard {
    /// Explorer becomes the parent: terminals and dev tools kill everything started
    /// below them, which would take an ordinary child down together with this app.
    pub fn start(before: isize) -> Result<Self, Box<dyn std::error::Error>> {
        let program = std::env::current_exe()?;
        let line = format!("\"{}\" {GUARD} {} {before}", program.display(), std::process::id());
        let mut line: Vec<u16> = line.encode_utf16().chain([0]).collect();
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(bar().ok_or("no Windows taskbar")?, Some(&mut pid));
            let explorer = OwnedHandle::from_raw_handle(OpenProcess(PROCESS_CREATE_PROCESS, false, pid)?.0);
            let parent = HANDLE(explorer.as_raw_handle());

            let mut size = 0;
            let _ = InitializeProcThreadAttributeList(None, 1, None, &mut size);
            let mut space = vec![0usize; size.div_ceil(size_of::<usize>())];
            let list = LPPROC_THREAD_ATTRIBUTE_LIST(space.as_mut_ptr().cast());
            InitializeProcThreadAttributeList(Some(list), 1, None, &mut size)?;
            UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_PARENT_PROCESS as usize,
                Some((&raw const parent).cast()),
                size_of::<HANDLE>(),
                None,
                None,
            )?;
            let mut startup = STARTUPINFOEXW { lpAttributeList: list, ..Default::default() };
            startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
            let mut made = PROCESS_INFORMATION::default();
            let result = CreateProcessW(
                None,
                Some(PWSTR(line.as_mut_ptr())),
                None,
                None,
                false,
                EXTENDED_STARTUPINFO_PRESENT | CREATE_NO_WINDOW,
                None,
                None,
                &startup.StartupInfo,
                &mut made,
            );
            DeleteProcThreadAttributeList(list);
            result?;
            let _ = CloseHandle(made.hThread);
            Ok(Self(OwnedHandle::from_raw_handle(made.hProcess.0)))
        }
    }

    /// End it without restoring anything.
    pub fn stop(self) {
        let process = HANDLE(self.0.as_raw_handle());
        unsafe {
            let _ = TerminateProcess(process, 0);
            WaitForSingleObject(process, 2000);
        }
    }
}

/// Do the guard's work if this process was started as one.
pub fn ran_as_guard() -> bool {
    let args: Vec<String> = std::env::args().collect();
    let [_, flag, pid, before] = args.as_slice() else { return false };
    if flag != GUARD {
        return false;
    }
    if let (Ok(pid), Ok(before)) = (pid.parse(), before.parse()) {
        unsafe {
            if let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                WaitForSingleObject(process, INFINITE);
                let _ = CloseHandle(process);
            }
        }
        restore(before);
    }
    true
}
