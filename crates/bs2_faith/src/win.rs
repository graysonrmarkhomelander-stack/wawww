//! The only Windows-specific code: memory access, keyboard, and the thread that runs the mod.

use crate::config::Config;
use crate::input::{InputBuilder, Keys};
use crate::mem::Memory;
use crate::runner::Runner;
use std::ffi::c_void;
use std::io::Write;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{BOOL, HINSTANCE, TRUE};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{
    VirtualQuery, MEMORY_BASIC_INFORMATION, MEM_COMMIT, PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY, PAGE_GUARD,
    PAGE_NOACCESS, PAGE_READWRITE, PAGE_WRITECOPY,
};
use windows_sys::Win32::System::SystemServices::DLL_PROCESS_ATTACH;
use windows_sys::Win32::System::Threading::CreateThread;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_F8, VK_LBUTTON, VK_SHIFT, VK_SPACE,
};

/// Memory of our own process, checked page by page so a bad address is an error, not a crash.
pub struct ProcMem;

fn region_ok(addr: usize, len: usize, writable: bool) -> bool {
    if len == 0 {
        return true;
    }
    let mut at = addr;
    let end = match addr.checked_add(len) {
        Some(e) => e,
        None => return false,
    };
    while at < end {
        let mut mbi: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        let got = unsafe { VirtualQuery(at as *const c_void, &mut mbi, std::mem::size_of::<MEMORY_BASIC_INFORMATION>()) };
        if got == 0 || mbi.State != MEM_COMMIT || mbi.Protect & (PAGE_NOACCESS | PAGE_GUARD) != 0 || mbi.Protect == 0 {
            return false;
        }
        if writable
            && mbi.Protect & (PAGE_READWRITE | PAGE_WRITECOPY | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY) == 0
        {
            return false;
        }
        at = mbi.BaseAddress as usize + mbi.RegionSize;
    }
    true
}

impl Memory for ProcMem {
    fn read(&self, addr: usize, out: &mut [u8]) -> bool {
        if !region_ok(addr, out.len(), false) {
            return false;
        }
        unsafe { std::ptr::copy_nonoverlapping(addr as *const u8, out.as_mut_ptr(), out.len()) };
        true
    }

    fn write(&self, addr: usize, data: &[u8]) -> bool {
        if !region_ok(addr, data.len(), true) {
            return false;
        }
        unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), addr as *mut u8, data.len()) };
        true
    }
}

fn down(vk: u16) -> bool {
    (unsafe { GetAsyncKeyState(vk as i32) } as u16) & 0x8000 != 0
}

fn keys() -> Keys {
    Keys {
        forward: down(b'W' as u16),
        back: down(b'S' as u16),
        left: down(b'A' as u16),
        right: down(b'D' as u16),
        jump: down(VK_SPACE),
        crouch: down(VK_SHIFT) || down(VK_CONTROL) || down(b'C' as u16),
        turn: down(b'Q' as u16),
        melee: down(VK_LBUTTON) || down(b'F' as u16),
        toggle: down(VK_F8),
    }
}

fn module_base(name: &Option<String>) -> usize {
    let h = match name {
        None => unsafe { GetModuleHandleW(std::ptr::null()) },
        Some(n) => {
            let w: Vec<u16> = n.encode_utf16().chain(std::iter::once(0)).collect();
            unsafe { GetModuleHandleW(w.as_ptr()) }
        }
    };
    h as usize
}

fn logger(path: &str) -> impl FnMut(String) {
    let path = path.to_string();
    move |line: String| {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
            let _ = writeln!(f, "{line}");
        }
    }
}

fn run() {
    let text = match std::fs::read_to_string("bs2faith.ini") {
        Ok(t) => t,
        Err(e) => {
            logger("bs2faith.log")(format!("cannot read bs2faith.ini: {e}"));
            return;
        }
    };
    let cfg = match Config::parse(&text) {
        Ok(c) => c,
        Err(e) => {
            logger("bs2faith.log")(format!("bs2faith.ini: {e}"));
            return;
        }
    };
    let mut log = logger(&cfg.log_path);
    let base = module_base(&cfg.module);
    log(format!("bs2faith started, mode={:?}, module base=0x{base:X}", cfg.mode));
    let period = Duration::from_secs_f32(1.0 / cfg.hz);
    let mut runner = Runner::new(cfg);
    let mut builder = InputBuilder::default();
    let mut last = Instant::now();
    loop {
        std::thread::sleep(period);
        let now = Instant::now();
        let dt = (now - last).as_secs_f32();
        last = now;
        let (input, toggle) = builder.build(keys());
        // A bug here must never take the game down with it.
        let r = catch_unwind(AssertUnwindSafe(|| {
            runner.tick(dt, &ProcMem, base, &input, toggle, None, &mut log);
        }));
        if r.is_err() {
            log("internal error, mod stopped".into());
            return;
        }
    }
}

unsafe extern "system" fn thread_main(_: *mut c_void) -> u32 {
    let _ = catch_unwind(run);
    0
}

#[no_mangle]
pub extern "system" fn DllMain(_h: HINSTANCE, reason: u32, _reserved: *mut c_void) -> BOOL {
    if reason == DLL_PROCESS_ATTACH {
        // Start the work on its own thread: nothing heavy may run inside DllMain.
        unsafe {
            CreateThread(std::ptr::null(), 0, Some(thread_main), std::ptr::null(), 0, std::ptr::null_mut());
        }
    }
    TRUE
}
