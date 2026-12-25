use std::ffi::c_void;
use std::ptr::{null, null_mut};

use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_DISABLE_REDIRECTS, WINHTTP_FLAG_SECURE,
    WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_LOCATION, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect,
    WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
};
use windows::core::{Error, HSTRING, PCWSTR, w};

use crate::error::{During, WindowsError};

const HTTPS: u16 = 443;
const OK: u32 = 200;
const NOT_FOUND: u32 = 404;
/// Longest wait for each step, in milliseconds.
const PATIENCE: i32 = 10_000;
const BLOCK: usize = 16 * 1024;

/// Reads a file from the internet over an encrypted connection. Refuses answers
/// other than "OK" and those with more than `largest` bytes.
pub fn download(host: &str, path: &str, largest: usize) -> Result<Vec<u8>, WindowsError> {
    download_with(host, path, largest, |_, _| {})
}

/// Like [`download`], and tells how many bytes there are so far, and how many
/// the server announced. That is zero if it did not.
pub fn download_with(
    host: &str,
    path: &str,
    largest: usize,
    progress: impl FnMut(usize, usize),
) -> Result<Vec<u8>, WindowsError> {
    read(host, path, largest, progress).during("download from the internet")
}

/// Where a page leads to, or `None` if there is no such page or it leads nowhere.
pub fn redirect_of(host: &str, path: &str) -> Result<Option<String>, WindowsError> {
    redirect(host, path).during("ask on the internet")
}

fn redirect(host: &str, path: &str) -> windows::core::Result<Option<String>> {
    let answer = Answer::to(host, path, WINHTTP_DISABLE_REDIRECTS)?;
    match answer.number(WINHTTP_QUERY_STATUS_CODE)? {
        301 | 302 | 303 | 307 | 308 => answer.location().map(Some),
        OK | NOT_FOUND => Ok(None),
        status => Err(refused(status)),
    }
}

fn read(
    host: &str,
    path: &str,
    largest: usize,
    mut progress: impl FnMut(usize, usize),
) -> windows::core::Result<Vec<u8>> {
    let answer = Answer::to(host, path, 0)?;
    let status = answer.number(WINHTTP_QUERY_STATUS_CODE)?;
    if status != OK {
        return Err(refused(status));
    }
    let announced = answer.number(WINHTTP_QUERY_CONTENT_LENGTH).unwrap_or(0) as usize;
    let mut data = Vec::new();
    loop {
        let start = data.len();
        data.resize(start + BLOCK, 0);
        let mut count = 0;
        // SAFETY: there is room for a whole block behind `start`.
        unsafe {
            WinHttpReadData(
                answer.request.0,
                data[start..].as_mut_ptr().cast(),
                BLOCK as u32,
                &mut count,
            )
        }?;
        data.truncate(start + count as usize);
        if count == 0 {
            return Ok(data);
        }
        if data.len() > largest {
            return Err(Error::new(E_FAIL, "the file is too large"));
        }
        progress(data.len(), announced);
    }
}

fn refused(status: u32) -> Error {
    Error::new(E_FAIL, format!("the server answered {status}"))
}

/// What a server answered. The handles close from the inside out.
struct Answer {
    request: Handle,
    _connection: Handle,
    _session: Handle,
}

impl Answer {
    fn to(host: &str, path: &str, disabled: u32) -> windows::core::Result<Self> {
        let no_text = PCWSTR::null();
        // Says nothing about the user or the computer.
        let session = Handle::new(unsafe {
            WinHttpOpen(
                w!("ShadowCut"),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                no_text,
                no_text,
                0,
            )
        })?;
        unsafe { WinHttpSetTimeouts(session.0, PATIENCE, PATIENCE, PATIENCE, PATIENCE) }?;
        let connection =
            Handle::new(unsafe { WinHttpConnect(session.0, &HSTRING::from(host), HTTPS, 0) })?;
        let request = Handle::new(unsafe {
            WinHttpOpenRequest(
                connection.0,
                w!("GET"),
                &HSTRING::from(path),
                no_text,
                no_text,
                null(),
                WINHTTP_FLAG_SECURE,
            )
        })?;
        unsafe {
            if disabled != 0 {
                WinHttpSetOption(
                    Some(request.0),
                    WINHTTP_OPTION_DISABLE_FEATURE,
                    Some(&disabled.to_le_bytes()),
                )?;
            }
            WinHttpSendRequest(request.0, None, None, 0, 0, 0)?;
            WinHttpReceiveResponse(request.0, null_mut())?;
        }
        Ok(Self {
            request,
            _connection: connection,
            _session: session,
        })
    }

    fn number(&self, header: u32) -> windows::core::Result<u32> {
        let mut number = 0u32;
        let mut size = size_of::<u32>() as u32;
        unsafe {
            WinHttpQueryHeaders(
                self.request.0,
                header | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some((&raw mut number).cast()),
                &mut size,
                null_mut(),
            )
        }?;
        Ok(number)
    }

    fn location(&self) -> windows::core::Result<String> {
        let mut text = [0u16; 2048];
        let mut size = size_of_val(&text) as u32;
        unsafe {
            WinHttpQueryHeaders(
                self.request.0,
                WINHTTP_QUERY_LOCATION,
                PCWSTR::null(),
                Some(text.as_mut_ptr().cast()),
                &mut size,
                null_mut(),
            )
        }?;
        Ok(String::from_utf16_lossy(&text[..size as usize / 2]))
    }
}
struct Handle(*mut c_void);

impl Handle {
    fn new(handle: *mut c_void) -> windows::core::Result<Self> {
        if handle.is_null() {
            return Err(Error::from_thread());
        }
        Ok(Self(handle))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // Nothing can be done if this fails.
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}
