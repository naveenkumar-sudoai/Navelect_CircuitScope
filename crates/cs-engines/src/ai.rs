//! Optional, user-configured text-assistance command adapter.
//!
//! CircuitScope does not bundle an AI provider, does not make network requests
//! in this module, and does not interpret assistant output. The user supplies
//! an executable and arguments; the prompt is written to stdin and text is
//! read from stdout. The response is advisory text only and no numerical
//! solver or analysis state reads it.

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use thiserror::Error;

const MAX_STDOUT_BYTES: usize = 200_000;
const MAX_STDERR_BYTES: usize = 64_000;

#[derive(Debug, Error, Clone)]
pub enum AssistantError {
    #[error("assistant command is empty")]
    EmptyCommand,
    #[error("assistant timeout must be greater than zero seconds")]
    InvalidTimeout,
    #[error("assistant command could not be started: {0}")]
    Spawn(String),
    #[error("assistant I/O failed: {0}")]
    Io(String),
    #[error("assistant command timed out after {0} seconds")]
    Timeout(u64),
    #[error("assistant command failed (exit {code:?}): {stderr}")]
    Failed { code: Option<i32>, stderr: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssistantResponse {
    pub command: String,
    pub text: String,
    pub stderr_tail: String,
    pub exit_code: Option<i32>,
    pub elapsed_seconds: f64,
    pub output_truncated: bool,
    pub warnings: Vec<String>,
}

/// Run a user-configured assistant command with `prompt` on stdin.
///
/// The command string is split on whitespace into executable and arguments;
/// no shell is involved and paths with spaces are not supported. The command
/// inherits the user's environment and permissions. CircuitScope does not
/// supply credentials, endpoints or network access itself.
pub fn run_assistant_command(
    command: &str,
    prompt: &str,
    timeout_seconds: u64,
) -> Result<AssistantResponse, AssistantError> {
    if timeout_seconds == 0 {
        return Err(AssistantError::InvalidTimeout);
    }
    let mut tokens = command.split_whitespace();
    let Some(executable) = tokens.next() else {
        return Err(AssistantError::EmptyCommand);
    };
    let arguments = tokens.collect::<Vec<_>>();
    if executable.is_empty() {
        return Err(AssistantError::EmptyCommand);
    }
    let mut child = Command::new(executable)
        .args(&arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| AssistantError::Spawn(format!("`{executable}`: {error}")))?;
    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| AssistantError::Io("could not open assistant stdin".to_owned()))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| AssistantError::Io("could not open assistant stdout".to_owned()))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| AssistantError::Io("could not open assistant stderr".to_owned()))?;

    let prompt = prompt.to_owned();
    let writer = thread::spawn(move || -> Result<(), String> {
        let mut stdin = stdin;
        stdin
            .write_all(prompt.as_bytes())
            .map_err(|error| format!("could not write assistant prompt: {error}"))?;
        stdin
            .flush()
            .map_err(|error| format!("could not flush assistant prompt: {error}"))
    });
    let stdout_reader = thread::spawn(move || read_limited(stdout, MAX_STDOUT_BYTES));
    let stderr_reader = thread::spawn(move || read_limited(stderr, MAX_STDERR_BYTES));

    let started = Instant::now();
    let deadline = Duration::from_secs(timeout_seconds);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if started.elapsed() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(AssistantError::Timeout(timeout_seconds));
                }
                thread::sleep(Duration::from_millis(25));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(AssistantError::Io(format!(
                    "could not wait for assistant command: {error}"
                )));
            }
        }
    };
    let prompt_result = writer
        .join()
        .map_err(|_| AssistantError::Io("assistant prompt worker panicked".to_owned()))?;
    let (stdout, stdout_truncated) = stdout_reader
        .join()
        .map_err(|_| AssistantError::Io("assistant stdout worker panicked".to_owned()))??;
    let (stderr, stderr_truncated) = stderr_reader
        .join()
        .map_err(|_| AssistantError::Io("assistant stderr worker panicked".to_owned()))??;
    let stderr_tail = tail(&stderr, 20);
    if !status.success() {
        return Err(AssistantError::Failed {
            code: status.code(),
            stderr: if stderr_tail.is_empty() {
                "no stderr output".to_owned()
            } else {
                stderr_tail
            },
        });
    }
    if let Err(error) = prompt_result {
        return Err(AssistantError::Io(error));
    }
    let mut warnings = Vec::new();
    if stdout_truncated || stderr_truncated {
        warnings.push(format!(
            "Assistant output exceeded the capture limit ({} bytes stdout); excess text was discarded.",
            MAX_STDOUT_BYTES
        ));
    }
    if !stderr_tail.is_empty() {
        warnings.push(format!("Provider stderr: {stderr_tail}"));
    }
    if stdout.trim().is_empty() {
        warnings.push("The assistant returned no text.".to_owned());
    }
    Ok(AssistantResponse {
        command: command.to_owned(),
        text: stdout,
        stderr_tail,
        exit_code: status.code(),
        elapsed_seconds: started.elapsed().as_secs_f64(),
        output_truncated: stdout_truncated,
        warnings,
    })
}

fn read_limited<R: Read>(mut reader: R, limit: usize) -> Result<(String, bool), AssistantError> {
    let mut collected = Vec::new();
    let mut truncated = false;
    let mut buffer = [0_u8; 8192];
    loop {
        let read = reader.read(&mut buffer).map_err(|error| {
            AssistantError::Io(format!("could not read assistant output: {error}"))
        })?;
        if read == 0 {
            break;
        }
        if collected.len() < limit {
            let take = (limit - collected.len()).min(read);
            collected.extend_from_slice(&buffer[..take]);
            if take < read {
                truncated = true;
            }
        } else {
            truncated = true;
        }
    }
    Ok((String::from_utf8_lossy(&collected).into_owned(), truncated))
}

fn tail(text: &str, line_count: usize) -> String {
    let lines = text.lines().collect::<Vec<_>>();
    let start = lines.len().saturating_sub(line_count);
    lines[start..].join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_an_empty_command() {
        assert!(matches!(
            run_assistant_command("  ", "hello", 5),
            Err(AssistantError::EmptyCommand)
        ));
        assert!(matches!(
            run_assistant_command("cat", "hello", 0),
            Err(AssistantError::InvalidTimeout)
        ));
    }

    #[cfg(unix)]
    #[test]
    fn passes_prompt_on_stdin_and_returns_stdout() {
        let response = run_assistant_command("cat", "hello assistant\n", 5).unwrap();
        assert_eq!(response.text, "hello assistant\n");
        assert_eq!(response.exit_code, Some(0));
        assert!(!response.output_truncated);
    }

    #[cfg(unix)]
    #[test]
    fn reports_nonzero_exit_and_times_out() {
        let error = run_assistant_command("false", "ignored", 5).unwrap_err();
        assert!(matches!(error, AssistantError::Failed { .. }));
        let error = run_assistant_command("sleep 5", "ignored", 1).unwrap_err();
        assert!(matches!(error, AssistantError::Timeout(1)));
    }
}
