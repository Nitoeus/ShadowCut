use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::io::FromRawHandle;
use std::time::{Duration, Instant};

use shadowcut_platform::app_name;
use thiserror::Error;
use windows::Win32::Foundation::{ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, HANDLE};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows::core::HSTRING;

use crate::messages::{Request, Response};

/// Where the background service listens. Windows only lets the same user in.
pub fn service_pipe() -> String {
    format!(r"\\.\pipe\{}.Service", app_name())
}

const BUFFER_SIZE: u32 = 4096;
/// Much longer than any real message, but stops a faulty sender.
const LONGEST_MESSAGE: u64 = 1 << 20;
const BUSY_PATIENCE: Duration = Duration::from_secs(1);

#[derive(Debug, Error)]
pub enum ConnectionError {
    #[error("the ShadowCut service is not running")]
    NotRunning,
    #[error("the ShadowCut service is already running")]
    AlreadyRunning,
    #[error("the connection to the ShadowCut service failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("the ShadowCut service sent an unknown message: {0}")]
    Format(#[from] serde_json::Error),
}

/// Sends a request to the service and waits for its response.
pub fn send(pipe: &str, request: &Request) -> Result<Response, ConnectionError> {
    let mut connection = connect(pipe)?;
    write_message(&mut connection, request)?;
    read_message(&connection)
}

/// Answers requests, each on its own thread. Only returns if that is impossible.
pub fn serve<F>(pipe: &str, answer: F) -> Result<(), ConnectionError>
where
    F: Fn(Request) -> Response + Clone + Send + 'static,
{
    let mut next = listen(pipe, true)?;
    loop {
        wait_for_client(&next)?;
        let mut connection = std::mem::replace(&mut next, listen(pipe, false)?);
        let answer = answer.clone();
        std::thread::spawn(move || {
            // A client that disappears or sends nonsense only affects itself.
            if let Ok(request) = read_message(&connection) {
                let _ = write_message(&mut connection, &answer(request));
                // Closing earlier would discard what the client has not read yet.
                let _ = connection.sync_all();
            }
        });
    }
}

fn connect(pipe: &str) -> Result<File, ConnectionError> {
    let started = Instant::now();
    loop {
        match OpenOptions::new().read(true).write(true).open(pipe) {
            Ok(connection) => return Ok(connection),
            // The service is about to offer the next connection.
            Err(error)
                if error.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32)
                    && started.elapsed() < BUSY_PATIENCE =>
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(ConnectionError::NotRunning);
            }
            Err(error) => return Err(error.into()),
        }
    }
}

/// The first instance fails if another service already uses the name.
fn listen(pipe: &str, first: bool) -> Result<File, ConnectionError> {
    let mut access = PIPE_ACCESS_DUPLEX;
    if first {
        access |= FILE_FLAG_FIRST_PIPE_INSTANCE;
    }
    let handle = unsafe {
        CreateNamedPipeW(
            &HSTRING::from(pipe),
            access,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            BUFFER_SIZE,
            BUFFER_SIZE,
            0,
            None,
        )
    };
    if handle.is_invalid() {
        let error = std::io::Error::last_os_error();
        return Err(
            if first && error.kind() == std::io::ErrorKind::PermissionDenied {
                ConnectionError::AlreadyRunning
            } else {
                error.into()
            },
        );
    }
    // SAFETY: the new handle has no other owner.
    Ok(unsafe { File::from_raw_handle(handle.0) })
}

fn wait_for_client(pipe: &File) -> std::io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    match unsafe { ConnectNamedPipe(HANDLE(pipe.as_raw_handle()), None) } {
        // A client may be faster than this call, which is just as good.
        Err(error) if error.code() != ERROR_PIPE_CONNECTED.to_hresult() => Err(error.into()),
        _ => Ok(()),
    }
}

/// Messages are lines of JSON.
fn write_message(pipe: &mut File, message: &impl serde::Serialize) -> Result<(), ConnectionError> {
    let mut line = serde_json::to_vec(message)?;
    line.push(b'\n');
    pipe.write_all(&line)?;
    Ok(())
}

fn read_message<T: serde::de::DeserializeOwned>(pipe: &File) -> Result<T, ConnectionError> {
    let mut line = String::new();
    BufReader::new(pipe.take(LONGEST_MESSAGE)).read_line(&mut line)?;
    Ok(serde_json::from_str(&line)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::messages::Status;

    #[test]
    fn answers_many_clients_and_runs_only_once() {
        let pipe = format!(r"\\.\pipe\ShadowCut.Test.{}", std::process::id());
        assert!(matches!(
            send(&pipe, &Request::Status),
            Err(ConnectionError::NotRunning)
        ));

        let server = pipe.clone();
        std::thread::spawn(move || {
            serve(&server, |request| match request {
                Request::Status => Response::Status(Status {
                    recording_seconds: Some(7),
                    ..Status::default()
                }),
                _ => Response::Done,
            })
        });
        while matches!(
            send(&pipe, &Request::Status),
            Err(ConnectionError::NotRunning)
        ) {
            std::thread::sleep(Duration::from_millis(5));
        }

        let clients: Vec<_> = (0..20)
            .map(|_| {
                let pipe = pipe.clone();
                std::thread::spawn(move || send(&pipe, &Request::Status).unwrap())
            })
            .collect();
        for client in clients {
            let Response::Status(status) = client.join().unwrap() else {
                panic!("unexpected response");
            };
            assert_eq!(status.recording_seconds, Some(7));
        }
        assert!(matches!(
            serve(&pipe, |_| Response::Done),
            Err(ConnectionError::AlreadyRunning)
        ));
    }
}
