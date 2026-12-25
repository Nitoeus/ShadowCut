use std::io::{BufRead, BufReader};
use std::process::{Child, ChildStdout, Command, Stdio};

use anyhow::{Context, Result, ensure};

/// What a helper prints once it is up and running.
const READY: &str = "ready";

/// Another copy of this program, so test windows and sounds do not count towards
/// the measured cost. It is closed when dropped.
pub struct Helper {
    process: Child,
    output: BufReader<ChildStdout>,
}

impl Helper {
    /// Starts `shadowcut-probe` with `args` and waits until it reports ready.
    pub fn spawn(args: &[&str]) -> Result<Self> {
        let mut process = Command::new(std::env::current_exe()?)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .context("could not start a test helper")?;
        let output = process.stdout.take().context("the helper has no output")?;
        let mut helper = Self {
            process,
            output: BufReader::new(output),
        };
        ensure!(
            helper.read_line()? == READY,
            "the test helper '{}' failed to start",
            args.join(" ")
        );
        Ok(helper)
    }

    pub fn process_id(&self) -> u32 {
        self.process.id()
    }

    /// Reads the helper's next line, or an empty one after it has exited.
    pub fn read_line(&mut self) -> Result<String> {
        let mut line = String::new();
        self.output.read_line(&mut line)?;
        Ok(line.trim().to_owned())
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        // Fails only if the helper already finished.
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

/// Tells the program that started this helper that it is running.
pub fn report_ready() {
    println!("{READY}");
}
