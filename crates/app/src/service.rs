use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use shadowcut_i18n::Texts;
use shadowcut_protocol::{ConnectionError, Request, Response, send, service_pipe};

use crate::app::{App, in_window};

const SERVICE_PROGRAM: &str = "shadowcut-service.exe";
/// Windows checks new programs for malware before their first start.
const START_PATIENCE: Duration = Duration::from_secs(20);

/// Why a request was not fulfilled.
#[derive(Debug)]
pub enum Failure {
    NotRunning,
    /// In the words of Windows or the service.
    Reason(String),
}

pub type Outcome = Result<Response, Failure>;
type Answer = Box<dyn FnOnce(&App, Outcome) + Send>;

impl Failure {
    /// Explains it to the user.
    pub fn text(&self, texts: &Texts) -> String {
        match self {
            Self::NotRunning => texts.get("record.offline"),
            Self::Reason(reason) => reason.clone(),
        }
    }

    /// What there is to say besides that it does not run.
    pub fn reason(&self) -> &str {
        match self {
            Self::NotRunning => "",
            Self::Reason(reason) => reason,
        }
    }
}

impl From<ConnectionError> for Failure {
    fn from(error: ConnectionError) -> Self {
        match error {
            ConnectionError::NotRunning => Self::NotRunning,
            error => Self::Reason(error.to_string()),
        }
    }
}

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
    match send(&service_pipe(), request)? {
        Response::Failed(reason) => Err(Failure::Reason(reason)),
        response => Ok(response),
    }
}

/// Starts the background service unless it runs, and waits until it answers.
pub fn start() -> Result<(), Failure> {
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
        .map_err(|error| Failure::Reason(error.to_string()))?
        .with_file_name(SERVICE_PROGRAM);
    let mut service = std::process::Command::new(&program)
        .spawn()
        .map_err(|error| Failure::Reason(format!("{}: {error}", program.display())))?;
    let started = Instant::now();
    while started.elapsed() < START_PATIENCE {
        if is_running() {
            return Ok(());
        }
        if let Ok(Some(status)) = service.try_wait() {
            return Err(Failure::Reason(format!("{SERVICE_PROGRAM}: {status}")));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Err(Failure::NotRunning)
}

#[cfg(test)]
mod tests {
    use shadowcut_i18n::Language;

    use super::*;

    #[test]
    fn a_missing_service_is_explained_in_the_language_of_the_window() {
        let texts = Texts::new(Language::Turkish);
        let failure = Failure::from(ConnectionError::NotRunning);
        assert_eq!(failure.text(&texts), "Arka plan hizmeti çalışmıyor");
        assert_eq!(failure.reason(), "");
        let error = std::io::Error::other("no access");
        let failure = Failure::from(ConnectionError::from(error));
        assert!(failure.text(&texts).contains("no access"));
    }
}
