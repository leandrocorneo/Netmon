use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows_sys::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    WinHttpWriteData, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};

use crate::util::wide;

const HOST: &str = "speed.cloudflare.com";
const WINHTTP_ACCESS_TYPE_DEFAULT_PROXY: u32 = 0;
const DOWN_PATH: &str = "/__down?bytes=25000000";
const UP_BODY: u32 = 25_000_000;
const WARMUP: Duration = Duration::from_secs(1);

pub struct SpeedResult {
    pub down_mbps: f32,
    pub up_mbps: Option<f32>,
}

struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

fn session() -> Option<Handle> {
    let ua = wide("netmon/0.1");
    let h = unsafe {
        WinHttpOpen(
            ua.as_ptr(),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            null(),
            null(),
            0,
        )
    };
    if h.is_null() {
        return None;
    }
    unsafe { WinHttpSetTimeouts(h, 5000, 5000, 10_000, 10_000) };
    Some(Handle(h))
}

fn request(sess: &Handle, verb: &str, path: &str) -> Option<(Handle, Handle)> {
    unsafe {
        let host = wide(HOST);
        let conn = WinHttpConnect(sess.0, host.as_ptr(), 443, 0);
        if conn.is_null() {
            return None;
        }
        let conn = Handle(conn);
        let v = wide(verb);
        let p = wide(path);
        let req = WinHttpOpenRequest(
            conn.0,
            v.as_ptr(),
            p.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        );
        if req.is_null() {
            return None;
        }
        Some((conn, Handle(req)))
    }
}

fn status_ok(req: &Handle) -> bool {
    let mut code: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    let ok = unsafe {
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            &mut code as *mut u32 as *mut c_void,
            &mut size,
            null_mut(),
        )
    };
    ok != 0 && (200..300).contains(&code)
}

fn measure<F>(conns: u32, secs: u32, worker: F) -> Option<f32>
where
    F: Fn(&AtomicU64, &AtomicBool) + Send + Sync + 'static,
{
    let bytes = Arc::new(AtomicU64::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let worker = Arc::new(worker);
    let mut threads = Vec::new();
    for _ in 0..conns {
        let (b, s, w) = (bytes.clone(), stop.clone(), worker.clone());
        if let Ok(t) = std::thread::Builder::new()
            .stack_size(64 * 1024)
            .spawn(move || w(&b, &s))
        {
            threads.push(t);
        }
    }
    let t_start = Instant::now();
    while bytes.load(Ordering::Relaxed) == 0 && t_start.elapsed() < Duration::from_secs(8) {
        std::thread::sleep(Duration::from_millis(20));
    }
    if bytes.load(Ordering::Relaxed) == 0 {
        stop.store(true, Ordering::Relaxed);
        for t in threads {
            let _ = t.join();
        }
        return None;
    }
    std::thread::sleep(WARMUP);
    let b0 = bytes.load(Ordering::Relaxed);
    let t0 = Instant::now();
    std::thread::sleep(Duration::from_secs(secs as u64));
    let b1 = bytes.load(Ordering::Relaxed);
    let dt = t0.elapsed().as_secs_f64();
    stop.store(true, Ordering::Relaxed);
    for t in threads {
        let _ = t.join();
    }
    if dt <= 0.0 || b1 <= b0 {
        return None;
    }
    Some(((b1 - b0) as f64 * 8.0 / dt / 1_000_000.0) as f32)
}

pub fn download(conns: u32, secs: u32) -> Option<f32> {
    let sess = Arc::new(session()?);
    measure(conns, secs, move |bytes, stop| {
        let mut buf = vec![0u8; 64 * 1024];
        while !stop.load(Ordering::Relaxed) {
            let Some((_conn, req)) = request(&sess, "GET", DOWN_PATH) else {
                return;
            };
            unsafe {
                if WinHttpSendRequest(req.0, null(), 0, null(), 0, 0, 0) == 0
                    || WinHttpReceiveResponse(req.0, null_mut()) == 0
                    || !status_ok(&req)
                {
                    return;
                }
                loop {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    let mut n: u32 = 0;
                    if WinHttpReadData(
                        req.0,
                        buf.as_mut_ptr() as *mut c_void,
                        buf.len() as u32,
                        &mut n,
                    ) == 0
                        || n == 0
                    {
                        break;
                    }
                    bytes.fetch_add(n as u64, Ordering::Relaxed);
                }
            }
        }
    })
}

pub fn upload(conns: u32, secs: u32) -> Option<f32> {
    let sess = Arc::new(session()?);
    measure(conns, secs, move |bytes, stop| {
        let chunk = vec![0x5Au8; 64 * 1024];
        while !stop.load(Ordering::Relaxed) {
            let Some((_conn, req)) = request(&sess, "POST", "/__up") else {
                return;
            };
            let headers = wide("Content-Type: application/octet-stream\r\n");
            unsafe {
                if WinHttpSendRequest(req.0, headers.as_ptr(), u32::MAX, null(), 0, UP_BODY, 0) == 0
                {
                    return;
                }
                let mut sent: u32 = 0;
                while sent < UP_BODY {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    let len = (chunk.len() as u32).min(UP_BODY - sent);
                    let mut n: u32 = 0;
                    if WinHttpWriteData(req.0, chunk.as_ptr() as *const c_void, len, &mut n) == 0
                        || n == 0
                    {
                        return;
                    }
                    sent += n;
                    bytes.fetch_add(n as u64, Ordering::Relaxed);
                }
                WinHttpReceiveResponse(req.0, null_mut());
            }
        }
    })
}

pub fn run(conns: u32, down_secs: u32, up_secs: u32) -> Option<SpeedResult> {
    let down_mbps = download(conns, down_secs)?;
    let up_mbps = if up_secs > 0 {
        upload(conns, up_secs)
    } else {
        None
    };
    Some(SpeedResult { down_mbps, up_mbps })
}
