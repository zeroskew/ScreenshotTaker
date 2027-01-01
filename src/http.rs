//! Downloads for the updates, without a library for it: Windows has WinHTTP, Linux has curl.

use anyhow::{Result, bail};

/// `progress` gets the bytes so far.
#[cfg(windows)]
pub fn get(url: &str, progress: &mut dyn FnMut(u64)) -> Result<Vec<u8>> {
    use anyhow::Context;
    use std::{ffi::c_void, ptr::{null, null_mut}};
    use windows_sys::Win32::{Foundation::GetLastError, Networking::WinHttp::*};

    struct Handle(*mut c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
    fn error() -> anyhow::Error {
        match unsafe { GetLastError() } {
            ERROR_WINHTTP_TIMEOUT => anyhow::anyhow!("the server doesn't answer"),
            ERROR_WINHTTP_NAME_NOT_RESOLVED | ERROR_WINHTTP_CANNOT_CONNECT | ERROR_WINHTTP_CONNECTION_ERROR => anyhow::anyhow!("no connection to the server"),
            ERROR_WINHTTP_SECURE_FAILURE => anyhow::anyhow!("no secure connection to the server"),
            e => anyhow::anyhow!("network error {e}"),
        }
    }
    let handle = |h: *mut c_void| if h.is_null() { Err(error()) } else { Ok(Handle(h)) };
    let ok = |r: i32| if r == 0 { Err(error()) } else { Ok(()) };
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();

    let (host, path) = url.strip_prefix("https://").and_then(|u| u.split_once('/')).context("not an https address")?;
    unsafe {
        let session = handle(WinHttpOpen(wide("ScreenshotTaker").as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0))?;
        ok(WinHttpSetTimeouts(session.0, 15_000, 15_000, 30_000, 30_000))?;
        let server = handle(WinHttpConnect(session.0, wide(host).as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        let request = handle(WinHttpOpenRequest(server.0, wide("GET").as_ptr(), wide(&format!("/{path}")).as_ptr(), null(), null(), null(), WINHTTP_FLAG_SECURE))?;
        ok(WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0))?;
        ok(WinHttpReceiveResponse(request.0, null_mut()))?;
        let (mut status, mut size) = (0u32, 4u32);
        ok(WinHttpQueryHeaders(request.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, null(), (&raw mut status).cast(), &mut size, null_mut()))?;
        check_status(status)?;
        let mut out = Vec::new();
        let mut part = vec![0u8; 64 * 1024];
        loop {
            let mut read = 0;
            ok(WinHttpReadData(request.0, part.as_mut_ptr().cast(), part.len() as u32, &mut read))?;
            if read == 0 {
                return Ok(out);
            }
            out.extend_from_slice(&part[..read as usize]);
            progress(out.len() as u64);
        }
    }
}

#[cfg(not(windows))]
pub fn get(url: &str, progress: &mut dyn FnMut(u64)) -> Result<Vec<u8>> {
    use anyhow::Context;
    use std::{io::Read, process::{Command, Stdio}};
    // It gives up when nothing comes for 30 seconds. The status goes to the end of the output
    let mut curl = Command::new("curl")
        .args(["-sSL", "--proto", "=https", "--connect-timeout", "15", "--speed-limit", "1", "--speed-time", "30"])
        .args(["-A", "ScreenshotTaker", "-w", "%{http_code}", "--", url])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("can't start curl")?;
    let mut from = curl.stdout.take().context("no output of curl")?;
    let mut out = Vec::new();
    let mut part = vec![0u8; 64 * 1024];
    loop {
        let read = from.read(&mut part)?;
        if read == 0 {
            break;
        }
        out.extend_from_slice(&part[..read]);
        progress(out.len() as u64);
    }
    let end = curl.wait_with_output()?;
    if !end.status.success() {
        bail!("{}", String::from_utf8_lossy(&end.stderr).trim());
    }
    let status = out.split_off(out.len().saturating_sub(3));
    check_status(String::from_utf8_lossy(&status).parse()?)?;
    Ok(out)
}

fn check_status(status: u32) -> Result<()> {
    match status {
        200 => Ok(()),
        403 | 429 => bail!("too many requests to GitHub, try again later"),
        s => bail!("the server answered with error {s}"),
    }
}
