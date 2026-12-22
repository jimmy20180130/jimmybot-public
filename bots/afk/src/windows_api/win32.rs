//! Zero-CRT Win32 OS primitives for `#![no_std]` (`kernel32.dll` + `ws2_32.dll`).
//! Provides: GlobalAllocator (HeapAlloc), SRWLOCK Mutex, Channel, Threads, File I/O,
//! Console UTF-8/ANSI I/O, Env/CLI args, Clocks, and WinSock2 TCP streams.

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
#[cfg(not(test))]
use core::alloc::{GlobalAlloc, Layout};
use core::cell::UnsafeCell;
use core::ffi::c_void;
use core::ptr;

use crate::literals::s;

use super::strbuf::StrBuf;

// Win32 FFI Declarations (kernel32.dll + ws2_32.dll)

type Handle = *mut c_void;
const INVALID_HANDLE_VALUE: Handle = (-1isize) as Handle;
const STD_INPUT_HANDLE: u32 = (-10i32) as u32;
const STD_OUTPUT_HANDLE: u32 = (-11i32) as u32;
const STD_ERROR_HANDLE: u32 = (-12i32) as u32;
const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const FILE_SHARE_READ: u32 = 1;
const OPEN_EXISTING: u32 = 3;
const CREATE_ALWAYS: u32 = 2;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
const INVALID_FILE_ATTRIBUTES: u32 = 0xFFFF_FFFF;
const ENABLE_VIRTUAL_TERMINAL_PROCESSING: u32 = 0x0004;
const KEY_EVENT: u16 = 0x0001;

#[repr(C)]
#[derive(Clone, Copy)]
struct KeyEventRecord {
    key_down: i32,
    repeat_count: u16,
    vk_code: u16,
    scan_code: u16,
    u_char: u16,
    ctrl_state: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct InputRecord {
    event_type: u16,
    _pad: u16,
    key: KeyEventRecord,
    _extra: [u32; 2],
}

#[repr(C)]
struct FileTime {
    low: u32,
    high: u32,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetProcessHeap() -> Handle;
    fn HeapAlloc(heap: Handle, flags: u32, bytes: usize) -> *mut u8;
    fn HeapFree(heap: Handle, flags: u32, mem: *mut u8) -> i32;
    fn HeapReAlloc(heap: Handle, flags: u32, mem: *mut u8, bytes: usize) -> *mut u8;

    pub fn ExitProcess(code: u32) -> !;
    pub fn Sleep(ms: u32);
    pub fn GetTickCount64() -> u64;
    fn GetSystemTimeAsFileTime(ft: *mut FileTime);

    fn GetStdHandle(which: u32) -> Handle;
    fn SetConsoleOutputCP(cp: u32) -> i32;
    fn SetConsoleCP(cp: u32) -> i32;
    fn GetConsoleMode(h: Handle, mode: *mut u32) -> i32;
    fn SetConsoleMode(h: Handle, mode: u32) -> i32;
    fn PeekConsoleInputW(h: Handle, buf: *mut InputRecord, len: u32, read: *mut u32) -> i32;
    fn ReadConsoleInputW(h: Handle, buf: *mut InputRecord, len: u32, read: *mut u32) -> i32;
    fn FlushConsoleInputBuffer(h: Handle) -> i32;
    fn GetCommandLineW() -> *const u16;
    fn GetEnvironmentVariableW(name: *const u16, buf: *mut u16, size: u32) -> u32;

    fn CreateFileW(
        name: *const u16,
        access: u32,
        share: u32,
        sec: *const c_void,
        disp: u32,
        flags: u32,
        tmpl: Handle,
    ) -> Handle;
    fn ReadFile(h: Handle, buf: *mut u8, len: u32, read: *mut u32, overlapped: *mut c_void) -> i32;
    fn WriteFile(
        h: Handle,
        buf: *const u8,
        len: u32,
        written: *mut u32,
        overlapped: *mut c_void,
    ) -> i32;
    fn CloseHandle(h: Handle) -> i32;
    fn GetFileAttributesW(name: *const u16) -> u32;
    #[cfg(test)]
    fn GetTempPathW(len: u32, buf: *mut u16) -> u32;
    #[cfg(test)]
    fn DeleteFileW(name: *const u16) -> i32;

    fn CreateThread(
        sec: *const c_void,
        stack_size: usize,
        start: extern "system" fn(*mut c_void) -> u32,
        param: *mut c_void,
        flags: u32,
        tid: *mut u32,
    ) -> Handle;

    fn AcquireSRWLockExclusive(lock: *mut usize);
    fn ReleaseSRWLockExclusive(lock: *mut usize);
    fn SleepConditionVariableSRW(
        cv: *mut usize,
        lock: *mut usize,
        timeout_ms: u32,
        flags: u32,
    ) -> i32;
    fn WakeConditionVariable(cv: *mut usize);
    fn SetUnhandledExceptionFilter(filter: extern "system" fn(*mut c_void) -> i32) -> *mut c_void;
    fn LoadLibraryW(name: *const u16) -> Handle;
    fn GetProcAddress(module: Handle, name: *const u8) -> *const c_void;
}

// Global Allocator (Windows Process Heap, only active in `#![no_std]` mode)

#[cfg(not(test))]
pub struct WinHeap;

#[cfg(not(test))]
unsafe impl GlobalAlloc for WinHeap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        HeapAlloc(GetProcessHeap(), 0, layout.size().max(1))
    }
    unsafe fn dealloc(&self, ptr: *mut u8, _layout: Layout) {
        if !ptr.is_null() {
            HeapFree(GetProcessHeap(), 0, ptr);
        }
    }
    unsafe fn realloc(&self, ptr: *mut u8, _layout: Layout, new_size: usize) -> *mut u8 {
        HeapReAlloc(GetProcessHeap(), 0, ptr, new_size.max(1))
    }
}

#[cfg(not(test))]
#[global_allocator]
static ALLOCATOR: WinHeap = WinHeap;

// Compiler-rt / MSVC intrinsic symbol needed for large stack frames (>4KB) with `/NODEFAULTLIB`
#[cfg(not(test))]
#[no_mangle]
pub static _fltused: i32 = 0;

// Minimal x86-64 Windows stack probe (`__chkstk`) for `/NODEFAULTLIB` when any frame > 4 KB
#[cfg(all(not(test), target_arch = "x86_64"))]
#[no_mangle]
#[unsafe(naked)]
pub unsafe extern "C" fn __chkstk() {
    core::arch::naked_asm!(
        "push rcx",
        "push rax",
        "cmp rax, 0x1000",
        "lea rcx, [rsp + 24]",
        "jb 2f",
        "1:",
        "sub rcx, 0x1000",
        "test [rcx], rcx",
        "sub rax, 0x1000",
        "cmp rax, 0x1000",
        "ja 1b",
        "2:",
        "sub rcx, rax",
        "test [rcx], rcx",
        "pop rax",
        "pop rcx",
        "ret",
    );
}

// UTF-16 & Console / File / Env / Arg Helpers

pub fn to_wide(s: &str) -> Vec<u16> {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.push(0);
    v
}

pub fn init_console() {
    unsafe {
        SetConsoleOutputCP(65001);
        SetConsoleCP(65001);
        let h = GetStdHandle(STD_OUTPUT_HANDLE);
        let mut mode = 0u32;
        if GetConsoleMode(h, &mut mode) != 0 {
            SetConsoleMode(h, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
        }
        SetUnhandledExceptionFilter(unhandled_exception_filter);
    }
}

extern "system" fn unhandled_exception_filter(_info: *mut c_void) -> i32 {
    let msg = "[FATAL] 發生未預期的嚴重例外，程式即將結束\r\n";
    unsafe {
        let h = GetStdHandle(STD_ERROR_HANDLE);
        let mut w = 0u32;
        WriteFile(h, msg.as_ptr(), msg.len() as u32, &mut w, ptr::null_mut());
    }
    1 // EXCEPTION_EXECUTE_HANDLER
}

static CONSOLE_LOCK: Mutex<()> = Mutex::new(());

pub fn write_stdout(s: &str) {
    let _g = CONSOLE_LOCK.lock();
    unsafe {
        let h = GetStdHandle(STD_OUTPUT_HANDLE);
        let mut written = 0u32;
        WriteFile(h, s.as_ptr(), s.len() as u32, &mut written, ptr::null_mut());
    }
}

pub fn write_stderr(s: &str) {
    let _g = CONSOLE_LOCK.lock();
    unsafe {
        let h = GetStdHandle(STD_ERROR_HANDLE);
        let mut written = 0u32;
        WriteFile(h, s.as_ptr(), s.len() as u32, &mut written, ptr::null_mut());
    }
}

pub fn read_stdin_line(out: &mut String) -> bool {
    out.clear();
    let h = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
    let mut buf = Vec::new();
    let mut b = [0u8; 1];
    loop {
        let mut n = 0u32;
        let ok = unsafe { ReadFile(h, b.as_mut_ptr(), 1, &mut n, ptr::null_mut()) };
        if ok == 0 || n == 0 {
            if buf.is_empty() {
                return false;
            }
            break;
        }
        if b[0] == b'\n' {
            break;
        }
        if b[0] != b'\r' {
            buf.push(b[0]);
        }
    }
    *out = String::from_utf8_lossy(&buf).into_owned();
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitKeyResult {
    Pressed,
    CtrlC,
    Timeout,
    NotTty,
}

pub fn wait_any_key_ms(timeout_ms: u64) -> WaitKeyResult {
    unsafe {
        let h = GetStdHandle(STD_INPUT_HANDLE);
        let mut mode = 0u32;
        if GetConsoleMode(h, &mut mode) == 0 {
            return WaitKeyResult::NotTty;
        }
        FlushConsoleInputBuffer(h);
        let deadline = tick_ms().saturating_add(timeout_ms);
        while tick_ms() < deadline {
            let mut rec = InputRecord {
                event_type: 0,
                _pad: 0,
                key: KeyEventRecord {
                    key_down: 0,
                    repeat_count: 0,
                    vk_code: 0,
                    scan_code: 0,
                    u_char: 0,
                    ctrl_state: 0,
                },
                _extra: [0; 2],
            };
            let mut read = 0u32;
            if PeekConsoleInputW(h, &mut rec, 1, &mut read) != 0 && read > 0 {
                ReadConsoleInputW(h, &mut rec, 1, &mut read);
                if rec.event_type == KEY_EVENT && rec.key.key_down != 0 {
                    if rec.key.u_char == 3 {
                        return WaitKeyResult::CtrlC;
                    }
                    if !matches!(rec.key.vk_code, 16 | 17 | 18 | 91 | 92) {
                        FlushConsoleInputBuffer(h);
                        return WaitKeyResult::Pressed;
                    }
                }
            }
            sleep_ms(30);
        }
        WaitKeyResult::Timeout
    }
}

pub fn get_env(name: &str) -> Option<String> {
    let w = to_wide(name);
    let mut buf = vec![0u16; 1024];
    let n = unsafe { GetEnvironmentVariableW(w.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) };
    if n == 0 || n as usize >= buf.len() {
        return None;
    }
    Some(String::from_utf16_lossy(&buf[..n as usize]))
}

#[cfg(test)]
pub fn temp_dir() -> String {
    let mut buf = vec![0u16; 512];
    let n = unsafe { GetTempPathW(buf.len() as u32, buf.as_mut_ptr()) };
    if n == 0 || n as usize >= buf.len() {
        String::from(".")
    } else {
        String::from_utf16_lossy(&buf[..n as usize])
    }
}

pub fn get_args() -> Vec<String> {
    let raw = unsafe {
        let p = GetCommandLineW();
        if p.is_null() {
            return Vec::new();
        }
        let mut len = 0usize;
        while *p.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(core::slice::from_raw_parts(p, len))
    };
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for ch in raw.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            ' ' | '\t' if !in_quotes => {
                if !cur.is_empty() {
                    args.push(core::mem::take(&mut cur));
                }
            }
            _ => cur.push(ch),
        }
    }
    if !cur.is_empty() {
        args.push(cur);
    }
    args
}

pub fn path_exists(path: &str) -> bool {
    let w = to_wide(path);
    unsafe { GetFileAttributesW(w.as_ptr()) != INVALID_FILE_ATTRIBUTES }
}

#[cfg(test)]
pub fn delete_file(path: &str) {
    let w = to_wide(path);
    unsafe {
        DeleteFileW(w.as_ptr());
    }
}

pub fn read_file_to_string(path: &str) -> Result<String, String> {
    let w = to_wide(path);
    let h = unsafe {
        CreateFileW(
            w.as_ptr(),
            GENERIC_READ,
            FILE_SHARE_READ,
            ptr::null(),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            ptr::null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE || h.is_null() {
        return Err(String::from(s!("無法開啟檔案")));
    }
    let mut out = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let mut n = 0u32;
        let ok = unsafe {
            ReadFile(
                h,
                chunk.as_mut_ptr(),
                chunk.len() as u32,
                &mut n,
                ptr::null_mut(),
            )
        };
        if ok == 0 || n == 0 {
            break;
        }
        out.extend_from_slice(&chunk[..n as usize]);
    }
    unsafe { CloseHandle(h) };
    Ok(String::from_utf8_lossy(&out).into_owned())
}

pub fn write_file_bytes(path: &str, data: &[u8]) -> Result<(), String> {
    let w = to_wide(path);
    let h = unsafe {
        CreateFileW(
            w.as_ptr(),
            GENERIC_WRITE,
            0,
            ptr::null(),
            CREATE_ALWAYS,
            FILE_ATTRIBUTE_NORMAL,
            ptr::null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE || h.is_null() {
        return Err(String::from(s!("無法建立檔案")));
    }
    let mut off = 0usize;
    while off < data.len() {
        let mut written = 0u32;
        let ok = unsafe {
            WriteFile(
                h,
                data.as_ptr().add(off),
                (data.len() - off) as u32,
                &mut written,
                ptr::null_mut(),
            )
        };
        if ok == 0 || written == 0 {
            unsafe { CloseHandle(h) };
            return Err(String::from(s!("寫入檔案失敗")));
        }
        off += written as usize;
    }
    unsafe { CloseHandle(h) };
    Ok(())
}

/// Current UNIX timestamp in milliseconds (from Windows FILETIME since 1601-01-01).
pub fn unix_millis() -> i64 {
    let mut ft = FileTime { low: 0, high: 0 };
    unsafe { GetSystemTimeAsFileTime(&mut ft) };
    let ticks = ((ft.high as u64) << 32) | (ft.low as u64);
    // 100ns ticks between 1601-01-01 and 1970-01-01 = 116_444_736_000_000_000
    let unix_100ns = ticks.saturating_sub(116_444_736_000_000_000);
    (unix_100ns / 10_000) as i64
}

pub fn unix_secs() -> u64 {
    (unix_millis() / 1000).max(0) as u64
}

pub fn tick_ms() -> u64 {
    unsafe { GetTickCount64() }
}

pub fn sleep_ms(ms: u32) {
    unsafe { Sleep(ms) };
}

// Lightweight SRWLOCK Mutex & MPSC Channel & Thread Spawner

pub struct Mutex<T> {
    lock: UnsafeCell<usize>,
    val: UnsafeCell<T>,
}

unsafe impl<T: Send> Sync for Mutex<T> {}
unsafe impl<T: Send> Send for Mutex<T> {}

pub struct MutexGuard<'a, T> {
    m: &'a Mutex<T>,
}

impl<T> Mutex<T> {
    pub const fn new(val: T) -> Self {
        Self {
            lock: UnsafeCell::new(0),
            val: UnsafeCell::new(val),
        }
    }

    pub fn lock(&self) -> MutexGuard<'_, T> {
        unsafe { AcquireSRWLockExclusive(self.lock.get()) };
        MutexGuard { m: self }
    }
}

impl<T> core::ops::Deref for MutexGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        unsafe { &*self.m.val.get() }
    }
}

impl<T> core::ops::DerefMut for MutexGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        unsafe { &mut *self.m.val.get() }
    }
}

impl<T> Drop for MutexGuard<'_, T> {
    fn drop(&mut self) {
        unsafe { ReleaseSRWLockExclusive(self.m.lock.get()) };
    }
}

pub struct Channel<T> {
    lock: UnsafeCell<usize>,
    cv: UnsafeCell<usize>,
    queue: UnsafeCell<VecDeque<T>>,
}

unsafe impl<T: Send> Sync for Channel<T> {}
unsafe impl<T: Send> Send for Channel<T> {}

impl<T> Channel<T> {
    pub const fn new() -> Self {
        Self {
            lock: UnsafeCell::new(0),
            cv: UnsafeCell::new(0),
            queue: UnsafeCell::new(VecDeque::new()),
        }
    }

    pub fn send(&self, item: T) {
        unsafe {
            AcquireSRWLockExclusive(self.lock.get());
            (*self.queue.get()).push_back(item);
            ReleaseSRWLockExclusive(self.lock.get());
            WakeConditionVariable(self.cv.get());
        }
    }

    pub fn try_recv(&self) -> Option<T> {
        unsafe {
            AcquireSRWLockExclusive(self.lock.get());
            let item = (*self.queue.get()).pop_front();
            ReleaseSRWLockExclusive(self.lock.get());
            item
        }
    }

    pub fn recv_timeout_ms(&self, ms: u32) -> Option<T> {
        unsafe {
            AcquireSRWLockExclusive(self.lock.get());
            if let Some(item) = (*self.queue.get()).pop_front() {
                ReleaseSRWLockExclusive(self.lock.get());
                return Some(item);
            }
            SleepConditionVariableSRW(self.cv.get(), self.lock.get(), ms, 0);
            let item = (*self.queue.get()).pop_front();
            ReleaseSRWLockExclusive(self.lock.get());
            item
        }
    }
}

pub fn spawn_thread<F: FnOnce() + Send + 'static>(f: F) {
    extern "system" fn trampoline(param: *mut c_void) -> u32 {
        let b: Box<Box<dyn FnOnce() + Send>> = unsafe { Box::from_raw(param as *mut _) };
        b();
        0
    }
    let boxed: Box<Box<dyn FnOnce() + Send>> = Box::new(Box::new(f));
    let raw = Box::into_raw(boxed) as *mut c_void;
    unsafe {
        let h = CreateThread(ptr::null(), 0, trampoline, raw, 0, ptr::null_mut());
        if h.is_null() {
            drop(Box::from_raw(raw as *mut Box<dyn FnOnce() + Send>));
        } else {
            CloseHandle(h);
        }
    }
}

// WinSock2 Native TCP Stream (`ws2_32.dll`)

type Socket = usize;
const INVALID_SOCKET: Socket = !0usize;
const SOL_SOCKET: i32 = 0xFFFF;
const SO_KEEPALIVE: i32 = 0x0008;
const SO_SNDTIMEO: i32 = 0x1005;
const IPPROTO_TCP: i32 = 6;
const TCP_NODELAY: i32 = 1;
const AF_UNSPEC: i32 = 0;
const AF_INET: i32 = 2;
const SOCK_STREAM: i32 = 1;
const WSAEINTR: i32 = 10004;
const WSAETIMEDOUT: i32 = 10060;
const WSAEWOULDBLOCK: i32 = 10035;

#[repr(C)]
struct FdSet {
    fd_count: u32,
    fd_array: [Socket; 64],
}

#[repr(C)]
struct TimeVal {
    tv_sec: i32,
    tv_usec: i32,
}

#[repr(C)]
struct SockAddrIn {
    sin_family: u16,
    sin_port: u16,
    sin_addr: u32,
    sin_zero: [u8; 8],
}

#[repr(C)]
struct AddrInfoA {
    ai_flags: i32,
    ai_family: i32,
    ai_socktype: i32,
    ai_protocol: i32,
    ai_addrlen: usize,
    ai_canonname: *mut u8,
    ai_addr: *mut c_void,
    ai_next: *mut AddrInfoA,
}

#[link(name = "ws2_32")]
extern "system" {
    fn WSAStartup(ver: u16, data: *mut u8) -> i32;
    fn getaddrinfo(
        node: *const u8,
        service: *const u8,
        hints: *const AddrInfoA,
        res: *mut *mut AddrInfoA,
    ) -> i32;
    fn freeaddrinfo(res: *mut AddrInfoA);
    fn socket(af: i32, ty: i32, proto: i32) -> Socket;
    fn connect(s: Socket, name: *const c_void, namelen: i32) -> i32;
    fn setsockopt(s: Socket, level: i32, optname: i32, optval: *const u8, optlen: i32) -> i32;
    fn send(s: Socket, buf: *const u8, len: i32, flags: i32) -> i32;
    fn recv(s: Socket, buf: *mut u8, len: i32, flags: i32) -> i32;
    fn select(
        nfds: i32,
        readfds: *mut FdSet,
        writefds: *mut FdSet,
        exceptfds: *mut FdSet,
        timeout: *const TimeVal,
    ) -> i32;
    fn closesocket(s: Socket) -> i32;
    fn WSAGetLastError() -> i32;
}

static WSA_INIT: Mutex<bool> = Mutex::new(false);

fn ensure_wsa() {
    let mut done = WSA_INIT.lock();
    if !*done {
        let mut wsa_data = [0u8; 512];
        unsafe { WSAStartup(0x0202, wsa_data.as_mut_ptr()) };
        *done = true;
    }
}

const DNS_TYPE_A: u16 = 0x0001;
const DNS_TYPE_SRV: u16 = 0x0021;
const DNS_QUERY_STANDARD: u32 = 0;
const DNS_QUERY_BYPASS_CACHE: u32 = 0x0000_0008;

#[repr(C)]
struct Ip4Array {
    addr_count: u32,
    addr_array: [u32; 1],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct DnsSrvDataW {
    name_target: *const u16,
    priority: u16,
    weight: u16,
    port: u16,
    pad: u16,
}

#[repr(C)]
union DnsDataW {
    a_ip: u32,
    srv: DnsSrvDataW,
}

#[repr(C)]
struct DnsRecordW {
    next: *mut DnsRecordW,
    name: *const u16,
    w_type: u16,
    w_data_length: u16,
    flags: u32,
    dw_ttl: u32,
    dw_reserved: u32,
    data: DnsDataW,
}

type FnDnsQueryW = unsafe extern "system" fn(
    *const u16,
    u16,
    u32,
    *mut c_void,
    *mut *mut DnsRecordW,
    *mut c_void,
) -> i32;
type FnDnsRecordListFree = unsafe extern "system" fn(*mut DnsRecordW, i32);

fn load_dnsapi() -> Option<(FnDnsQueryW, FnDnsRecordListFree)> {
    let dll_name = to_wide(s!("dnsapi.dll"));
    let h = unsafe { LoadLibraryW(dll_name.as_ptr()) };
    if h.is_null() {
        return None;
    }
    let q_fn = unsafe { GetProcAddress(h, s!("DnsQuery_W\0").as_ptr()) };
    let f_fn = unsafe { GetProcAddress(h, s!("DnsRecordListFree\0").as_ptr()) };
    if q_fn.is_null() || f_fn.is_null() {
        return None;
    }
    Some(unsafe { (core::mem::transmute(q_fn), core::mem::transmute(f_fn)) })
}

fn from_wide_ptr(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe {
        let mut len = 0usize;
        while *p.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(core::slice::from_raw_parts(p, len))
    }
}

fn is_ip_or_localhost(host: &str) -> bool {
    if host.eq_ignore_ascii_case("localhost") || host.contains(':') {
        return true;
    }
    !host.is_empty() && host.bytes().all(|b| b.is_ascii_digit() || b == b'.')
}

fn query_srv_records(
    dns_query: FnDnsQueryW,
    dns_free: FnDnsRecordListFree,
    wq: &[u16],
    use_1111: bool,
) -> Option<(String, u16)> {
    let mut servers = Ip4Array {
        addr_count: 1,
        addr_array: [u32::from_ne_bytes([1, 1, 1, 1])],
    };
    let (opts, extra) = if use_1111 {
        (
            DNS_QUERY_BYPASS_CACHE,
            (&mut servers as *mut Ip4Array) as *mut c_void,
        )
    } else {
        (DNS_QUERY_STANDARD, ptr::null_mut())
    };
    let mut rec_ptr: *mut DnsRecordW = ptr::null_mut();
    let status = unsafe {
        dns_query(
            wq.as_ptr(),
            DNS_TYPE_SRV,
            opts,
            extra,
            &mut rec_ptr,
            ptr::null_mut(),
        )
    };
    if status != 0 || rec_ptr.is_null() {
        return None;
    }
    let mut best: Option<(u16, u16, u16, String)> = None;
    let mut cur = rec_ptr;
    while !cur.is_null() {
        unsafe {
            let r = &*cur;
            if r.w_type == DNS_TYPE_SRV {
                let srv = r.data.srv;
                let raw_t = from_wide_ptr(srv.name_target);
                let target = raw_t.trim_end_matches('.');
                if !target.is_empty() {
                    let cand = (srv.priority, srv.weight, srv.port, String::from(target));
                    let replace = match &best {
                        None => true,
                        Some(b) => cand.0 < b.0 || (cand.0 == b.0 && cand.1 > b.1),
                    };
                    if replace {
                        best = Some(cand);
                    }
                }
            }
            cur = r.next;
        }
    }
    unsafe { dns_free(rec_ptr, 1) };
    best.map(|(_, _, port, target)| (target, port))
}

/// Resolve IPv4 A records directly against Cloudflare DNS `1.1.1.1`.
/// Returns IPv4 addresses in network byte order (`sin_addr`).
pub fn resolve_a_via_1111(host: &str) -> Vec<u32> {
    let trimmed = host.trim();
    if trimmed.is_empty() || is_ip_or_localhost(trimmed) {
        return Vec::new();
    }
    let Some((dns_query, dns_free)) = load_dnsapi() else {
        return Vec::new();
    };
    let wq = to_wide(trimmed);
    let mut servers = Ip4Array {
        addr_count: 1,
        addr_array: [u32::from_ne_bytes([1, 1, 1, 1])],
    };
    let mut rec_ptr: *mut DnsRecordW = ptr::null_mut();
    let status = unsafe {
        dns_query(
            wq.as_ptr(),
            DNS_TYPE_A,
            DNS_QUERY_BYPASS_CACHE,
            (&mut servers as *mut Ip4Array) as *mut c_void,
            &mut rec_ptr,
            ptr::null_mut(),
        )
    };
    if status != 0 || rec_ptr.is_null() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut cur = rec_ptr;
    while !cur.is_null() {
        unsafe {
            let r = &*cur;
            if r.w_type == DNS_TYPE_A {
                out.push(r.data.a_ip);
            }
            cur = r.next;
        }
    }
    unsafe { dns_free(rec_ptr, 1) };
    out
}

/// Resolve Minecraft SRV record `_minecraft._tcp.<host>` via `dnsapi.dll`.
/// Tries default OS DNS first, then falls back to `1.1.1.1` if default fails.
pub fn resolve_minecraft_srv(host: &str, default_port: u16) -> (String, u16) {
    let trimmed = host.trim();
    if trimmed.is_empty() || is_ip_or_localhost(trimmed) {
        return (String::from(trimmed), default_port);
    }
    let Some((dns_query, dns_free)) = load_dnsapi() else {
        return (String::from(trimmed), default_port);
    };
    let mut q = StrBuf::new();
    q.push_str(s!("_minecraft._tcp.")).push_str(trimmed);
    let wq = to_wide(&q.s);

    let found = query_srv_records(dns_query, dns_free, &wq, false)
        .or_else(|| query_srv_records(dns_query, dns_free, &wq, true));

    if let Some((target, port)) = found {
        (target, if port > 0 { port } else { default_port })
    } else {
        (String::from(trimmed), default_port)
    }
}

fn try_connect_sockaddr(
    af: i32,
    ty: i32,
    proto: i32,
    addr: *const c_void,
    addrlen: i32,
) -> Result<Socket, i32> {
    let s = unsafe { socket(af, ty, proto) };
    if s == INVALID_SOCKET {
        return Err(unsafe { WSAGetLastError() });
    }
    let to: u32 = 15_000;
    unsafe {
        setsockopt(
            s,
            SOL_SOCKET,
            SO_SNDTIMEO,
            (&to as *const u32) as *const u8,
            4,
        );
    }
    if unsafe { connect(s, addr, addrlen) } == 0 {
        let one: i32 = 1;
        unsafe {
            setsockopt(
                s,
                IPPROTO_TCP,
                TCP_NODELAY,
                (&one as *const i32) as *const u8,
                4,
            );
            setsockopt(
                s,
                SOL_SOCKET,
                SO_KEEPALIVE,
                (&one as *const i32) as *const u8,
                4,
            );
        }
        Ok(s)
    } else {
        let err = unsafe { WSAGetLastError() };
        unsafe { closesocket(s) };
        Err(err)
    }
}

/// code is the WSA error, or getaddrinfo's when DNS failed
fn connect_error(what: &str, host: &str, port: u16, code: i32) -> String {
    let mut b = StrBuf::new();
    b.push_str(what)
        .push_str(" (")
        .push_str(host)
        .push_ch(':')
        .push_u64(port as u64)
        .push_str("，錯誤碼 ")
        .push_i64(code as i64)
        .push_ch(')');
    b.into_string()
}

fn io_error(what: &str, wsa: i32) -> String {
    let mut b = StrBuf::new();
    b.push_str(what)
        .push_str(" (錯誤碼 ")
        .push_i64(wsa as i64)
        .push_ch(')');
    b.into_string()
}

pub struct TcpStream {
    sock: Socket,
}

pub enum ReadStatus {
    Data(usize),
    Timeout,
    Eof,
}

impl TcpStream {
    pub fn connect(host: &str, port: u16) -> Result<Self, String> {
        ensure_wsa();
        let host = host.trim();
        let mut host_c = Vec::with_capacity(host.len() + 1);
        host_c.extend_from_slice(host.as_bytes());
        host_c.push(0);

        let mut port_buf = StrBuf::new();
        port_buf.push_u64(port as u64);
        let mut port_c = port_buf.into_string().into_bytes();
        port_c.push(0);

        let hints = AddrInfoA {
            ai_flags: 0,
            ai_family: AF_UNSPEC,
            ai_socktype: SOCK_STREAM,
            ai_protocol: IPPROTO_TCP,
            ai_addrlen: 0,
            ai_canonname: ptr::null_mut(),
            ai_addr: ptr::null_mut(),
            ai_next: ptr::null_mut(),
        };

        let mut res: *mut AddrInfoA = ptr::null_mut();
        let rc = unsafe { getaddrinfo(host_c.as_ptr(), port_c.as_ptr(), &hints, &mut res) };
        if rc != 0 || res.is_null() {
            // Default OS DNS failed -> fallback to Cloudflare 1.1.1.1
            let ips = resolve_a_via_1111(host);
            if ips.is_empty() {
                return Err(connect_error(
                    s!("DNS 查詢失敗，改用 1.1.1.1 也查不到"),
                    host,
                    port,
                    rc,
                ));
            }
            let mut last_err = 0i32;
            for ip in ips {
                let sa = SockAddrIn {
                    sin_family: AF_INET as u16,
                    sin_port: port.to_be(),
                    sin_addr: ip,
                    sin_zero: [0; 8],
                };
                match try_connect_sockaddr(
                    AF_INET,
                    SOCK_STREAM,
                    IPPROTO_TCP,
                    (&sa as *const SockAddrIn) as *const c_void,
                    core::mem::size_of::<SockAddrIn>() as i32,
                ) {
                    Ok(sock) => return Ok(Self { sock }),
                    Err(e) => last_err = e,
                }
            }
            return Err(connect_error(
                s!("經 1.1.1.1 解析後 TCP 連線失敗"),
                host,
                port,
                last_err,
            ));
        }

        let mut cur = res;
        let mut connected_sock = INVALID_SOCKET;
        let mut last_err: i32 = 0;
        while !cur.is_null() {
            let info = unsafe { &*cur };
            match try_connect_sockaddr(
                info.ai_family,
                info.ai_socktype,
                info.ai_protocol,
                info.ai_addr,
                info.ai_addrlen as i32,
            ) {
                Ok(s) => {
                    connected_sock = s;
                    break;
                }
                Err(e) => last_err = e,
            }
            cur = info.ai_next;
        }
        unsafe { freeaddrinfo(res) };

        if connected_sock == INVALID_SOCKET {
            return Err(connect_error(s!("TCP 連線失敗"), host, port, last_err));
        }
        Ok(Self {
            sock: connected_sock,
        })
    }

    pub fn write_all(&self, mut data: &[u8]) -> Result<(), String> {
        while !data.is_empty() {
            let n = unsafe { send(self.sock, data.as_ptr(), data.len().min(65536) as i32, 0) };
            if n > 0 {
                data = &data[n as usize..];
            } else {
                let err = unsafe { WSAGetLastError() };
                if err == WSAEINTR {
                    continue;
                }
                return Err(io_error("TCP 傳送失敗", err));
            }
        }
        Ok(())
    }

    /// Wait for socket readability via `select()` (avoiding Windows `SO_RCVTIMEO`, which
    /// cancels kernel IRPs on timeout and leaves TCP sockets in an indeterminate/aborted state),
    /// then read available bytes.
    pub fn read_timeout(&self, buf: &mut [u8], timeout_ms: u32) -> Result<ReadStatus, String> {
        let mut readfds = FdSet {
            fd_count: 1,
            fd_array: [0; 64],
        };
        readfds.fd_array[0] = self.sock;
        let tv = TimeVal {
            tv_sec: (timeout_ms / 1000) as i32,
            tv_usec: ((timeout_ms % 1000) * 1000) as i32,
        };
        let ready = unsafe { select(0, &mut readfds, ptr::null_mut(), ptr::null_mut(), &tv) };
        if ready == 0 {
            return Ok(ReadStatus::Timeout);
        }
        if ready < 0 {
            let err = unsafe { WSAGetLastError() };
            if err == WSAEINTR {
                return Ok(ReadStatus::Timeout);
            }
            return Err(io_error("TCP 等待資料失敗", err));
        }

        let n = unsafe { recv(self.sock, buf.as_mut_ptr(), buf.len() as i32, 0) };
        if n > 0 {
            Ok(ReadStatus::Data(n as usize))
        } else if n == 0 {
            Ok(ReadStatus::Eof)
        } else {
            let err = unsafe { WSAGetLastError() };
            if err == WSAETIMEDOUT || err == WSAEWOULDBLOCK || err == WSAEINTR {
                Ok(ReadStatus::Timeout)
            } else {
                Err(io_error("TCP 接收失敗", err))
            }
        }
    }
}

impl Drop for TcpStream {
    fn drop(&mut self) {
        if self.sock != INVALID_SOCKET {
            unsafe { closesocket(self.sock) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dns_1111_a_and_srv_lookup() {
        let ips = resolve_a_via_1111("jp.mcfallout.net");
        assert!(!ips.is_empty(), "1.1.1.1 should resolve jp.mcfallout.net");
        let (srv_host, srv_port) = resolve_minecraft_srv("mcfallout.net", 25565);
        assert_eq!(srv_host, "jp.mcfallout.net");
        assert_eq!(srv_port, 25565);
    }

    #[test]
    fn test_tcp_select_timeout_does_not_abort_socket() {
        let stream = TcpStream::connect("jp.mcfallout.net", 25565)
            .expect("should connect to jp.mcfallout.net:25565");
        let mut buf = [0u8; 256];
        for _ in 0..10 {
            match stream.read_timeout(&mut buf, 10) {
                Ok(ReadStatus::Timeout) => {}
                Ok(ReadStatus::Data(_)) => {}
                Ok(ReadStatus::Eof) => panic!("unexpected EOF"),
                Err(e) => panic!("select/recv failed: {}", e),
            }
        }
    }
}
