use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use shadowcut_protocol::{ConnectionError, Request, Response, send, service_pipe};

use crate::app::{App, in_window};

const SERVICE_PROGRAM: &str = "shadowcut-service.exe";
/// Windows checks new programs for malware before their first start.
const START_PATIENCE: Duration = Duration::from_secs(20);

/// Why a request was not fulfilled, for the user.
pub type Outcome = Result<Response, String>;
type Answer = Box<dyn FnOnce(&App, Outcome) + Send>;

/// Sends requests one after another without blocking the window.
pub struct ServiceLink {
    requests: Sender<(Request, Answer)>,
}

impl ServiceLink {
    pub fn start() -> Self {
        let (requests, received) = channel();
        std::thread::spawn(move || work(&received));
        Self { requests }
    }

    /// Runs `answer` on the thread of the window.
    pub fn send(&self, request: Request, answer: impl FnOnce(&App, Outcome) + Send + 'static) {
        self.requests
            .send((request, Box::new(answer)))
            .expect("the worker runs as long as this link exists");
    }
}

fn work(requests: &Receiver<(Request, Answer)>) {
    for (request, answer) in requests {
        let outcome = ask(&request);
        in_window(move |app| answer(app, outcome));
    }
}

/// Sends one request and waits for the answer.
pub fn ask(request: &Request) -> Outcome {
    match send(&service_pipe(), request) {
        Ok(Response::Failed(reason)) => Err(reason),
        Ok(response) => Ok(response),
        Err(error) => Err(error.to_string()),
    }
}

/// Starts the background service unless it runs, and waits until it answers.
pub fn start() -> Result<(), String> {
    let is_running = || {
        !matches!(
            send(&service_pipe(), &Request::Status),
            Err(ConnectionError::NotRunning)
        )
    };
    if is_running() {
        return Ok(());
    }
    let program = std::env::current_exe()
        .map_err(|error| error.to_string())?
        .with_file_name(SERVICE_PROGRAM);
    let mut service = std::process::Command::new(&program)
        .spawn()
        .map_err(|error| format!("{}: {error}", program.display()))?;
    let started = Instant::now();
    while started.elapsed() < START_PATIENCE {
        if is_running() {
            return Ok(());
        }
        if let Ok(Some(status)) = service.try_wait() {
            return Err(format!("{SERVICE_PROGRAM}: {status}"));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Err(ConnectionError::NotRunning.to_string())
}
