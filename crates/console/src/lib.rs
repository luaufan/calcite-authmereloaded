#[cfg(windows)]
pub fn detach_own_console() -> bool {
    use windows_sys::Win32::System::Console::{
        FreeConsole, GetConsoleProcessList, GetStdHandle, STD_ERROR_HANDLE, STD_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle,
    };
    const STREAMS: [STD_HANDLE; 3] = [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE];
    let mut processes = [0u32; 2];
    if unsafe { GetConsoleProcessList(processes.as_mut_ptr(), 2) } != 1 {
        return false;
    }
    let kept = STREAMS.map(|stream| unsafe { GetStdHandle(stream) });
    for stream in STREAMS {
        unsafe { SetStdHandle(stream, std::ptr::null_mut()) };
    }
    if unsafe { FreeConsole() } != 0 {
        return true;
    }
    for (stream, handle) in STREAMS.into_iter().zip(kept) {
        unsafe { SetStdHandle(stream, handle) };
    }
    false
}

#[cfg(not(windows))]
pub fn detach_own_console() -> bool {
    false
}
