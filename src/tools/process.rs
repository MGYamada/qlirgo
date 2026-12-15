//! Bound selected-tool execution and clean up its process group on failure.

use std::process::Command;

use crate::report::Diagnostic;

#[cfg(unix)]
pub(crate) use unix::{ToolScope, check_interruption, install_cli_handlers};

pub(super) const DEFAULT_STDOUT_LIMIT: usize = 4 * 1024 * 1024;

#[derive(Debug)]
pub(super) struct ToolOutput {
    pub(super) stdout: Vec<u8>,
    pub(super) status: i32,
    #[cfg(unix)]
    child: unix::ToolChild,
}

impl ToolOutput {
    /// Disarm process-group cleanup only after transport acceptance.
    pub(super) fn accept(self) {
        #[cfg(unix)]
        self.child.accept();
    }
}

pub(super) fn bounded_output(
    command: &mut Command,
    stdout_limit: usize,
) -> Result<ToolOutput, Diagnostic> {
    #[cfg(unix)]
    {
        unix::capture(command, std::time::Duration::from_secs(30), stdout_limit)
    }
    #[cfg(not(unix))]
    {
        let _ = (command, stdout_limit);
        Err(Diagnostic::error(
            "tool_execution",
            "tool",
            "Selected-tool process group control is unavailable on this platform.",
        ))
    }
}

#[cfg(unix)]
mod unix {
    use super::*;
    use std::io::{self, Read};
    use std::os::unix::process::CommandExt;
    use std::process::{Child, Stdio};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, mpsc};
    use std::thread::{self, JoinHandle};
    use std::time::{Duration, Instant};

    use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
    use rustix::process::{Pid, Signal, kill_process_group};

    use crate::tools::response::transport;

    struct Signals {
        immediate: Arc<AtomicBool>,
        interrupted: Arc<AtomicBool>,
    }

    static SIGNALS: std::sync::OnceLock<Signals> = std::sync::OnceLock::new();

    /// Defer termination only while a selected tool and its stages have owners.
    pub(crate) struct ToolScope;

    impl ToolScope {
        pub(crate) fn enter() -> Result<Self, Diagnostic> {
            check_interruption()?;
            if let Some(signals) = SIGNALS.get() {
                signals.immediate.store(false, Ordering::SeqCst);
            }
            Ok(Self)
        }
    }

    impl Drop for ToolScope {
        fn drop(&mut self) {
            if let Some(signals) = SIGNALS.get() {
                signals.immediate.store(true, Ordering::SeqCst);
            }
        }
    }

    /// Only the CLI may change signal handling. Library callers retain their
    /// handlers. A second interrupt restores immediate termination.
    pub(crate) fn install_cli_handlers() -> Result<(), Diagnostic> {
        use signal_hook::{
            consts::{SIGINT, SIGTERM},
            flag,
        };
        let immediate = Arc::new(AtomicBool::new(true));
        let interrupted = Arc::new(AtomicBool::new(false));
        for signal in [SIGINT, SIGTERM] {
            flag::register_conditional_default(signal, Arc::clone(&immediate))
                .and_then(|_| flag::register(signal, Arc::clone(&interrupted)))
                .and_then(|_| flag::register(signal, Arc::clone(&immediate)))
                .map_err(|error| {
                    execution_error(format!("Cannot handle tool interruption: {error}"))
                })?;
        }
        SIGNALS
            .set(Signals {
                immediate,
                interrupted,
            })
            .map_err(|_| execution_error("Tool handlers already installed."))
    }

    pub(crate) fn check_interruption() -> Result<(), Diagnostic> {
        if SIGNALS
            .get()
            .is_some_and(|flags| flags.interrupted.load(Ordering::SeqCst))
        {
            return Err(execution_error("Selected-tool execution was interrupted."));
        }
        Ok(())
    }

    #[derive(Debug)]
    pub(super) struct ToolChild {
        child: Child,
        group: Pid,
        finished: bool,
        // Outlive group termination, including SIGKILL at the deadline. Child
        // snapshots in this directory are removed by the surviving parent.
        _scratch: tempfile::TempDir,
    }

    impl ToolChild {
        pub(super) fn accept(mut self) {
            self.finished = true;
        }
    }

    impl Drop for ToolChild {
        fn drop(&mut self) {
            if !self.finished {
                let _ = kill_process_group(self.group, Signal::KILL);
                let _ = self.child.kill();
                let _ = self.child.wait();
            }
        }
    }

    struct Readers {
        cancelled: Arc<AtomicBool>,
        threads: Vec<JoinHandle<()>>,
    }

    impl Drop for Readers {
        fn drop(&mut self) {
            self.cancelled.store(true, Ordering::Relaxed);
            for reader in self.threads.drain(..) {
                let _ = reader.join();
            }
        }
    }

    fn execution_error(message: impl Into<String>) -> Diagnostic {
        Diagnostic::error("tool_execution", "tool", message)
    }

    fn deadline_error() -> Diagnostic {
        execution_error("The selected tool exceeded the 30-second execution limit.")
    }

    fn read_stream(
        stream: Box<dyn Read + Send>,
        is_stdout: bool,
        limit: usize,
        cancelled: &AtomicBool,
    ) -> Result<Vec<u8>, String> {
        let mut stream = stream.take(limit as u64 + 1);
        let mut bytes = Vec::new();
        let mut buffer = [0; 16 * 1024];
        loop {
            if cancelled.load(Ordering::Relaxed) {
                return Err("Selected-tool output capture was cancelled.".into());
            }
            match stream.read(&mut buffer) {
                Ok(0) => return Ok(bytes),
                Ok(count) => {
                    bytes.extend_from_slice(&buffer[..count]);
                    if !is_stdout || bytes.len() > limit {
                        return Ok(bytes);
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(error) => return Err(format!("Cannot read selected tool output: {error}")),
            }
        }
    }

    pub(super) fn capture(
        command: &mut Command,
        timeout: Duration,
        stdout_limit: usize,
    ) -> Result<ToolOutput, Diagnostic> {
        check_interruption()?;
        let scratch = tempfile::Builder::new()
            .prefix("qlirgo-child-")
            .tempdir()
            .map_err(|error| {
                execution_error(format!("Cannot create tool scratch directory: {error}"))
            })?;
        let scratch_path = scratch
            .path()
            .canonicalize()
            .map_err(|error| execution_error(error.to_string()))?;
        command
            .env("TMPDIR", scratch_path)
            .process_group(0)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .stdin(Stdio::null());
        let child = command
            .spawn()
            .map_err(|error| execution_error(format!("Cannot execute selected tool: {error}")))?;
        let mut child = ToolChild {
            group: Pid::from_child(&child),
            child,
            finished: false,
            _scratch: scratch,
        };
        let stdout = child.child.stdout.take().expect("piped child stdout");
        let stderr = child.child.stderr.take().expect("piped child stderr");
        // Cancellable nonblocking reads also bound cleanup if a descendant keeps a pipe open.
        for result in [
            fcntl_getfl(&stdout).and_then(|flags| fcntl_setfl(&stdout, flags | OFlags::NONBLOCK)),
            fcntl_getfl(&stderr).and_then(|flags| fcntl_setfl(&stderr, flags | OFlags::NONBLOCK)),
        ] {
            result.map_err(|error| {
                execution_error(format!("Cannot configure tool pipes: {error}"))
            })?;
        }
        let deadline = Instant::now() + timeout;
        let (sender, receiver) = mpsc::channel();
        let mut readers = Readers {
            cancelled: Arc::new(AtomicBool::new(false)),
            threads: Vec::new(),
        };
        for (is_stdout, stream, limit) in [
            (true, Box::new(stdout) as Box<dyn Read + Send>, stdout_limit),
            (false, Box::new(stderr) as Box<dyn Read + Send>, 64 * 1024),
        ] {
            let sender = sender.clone();
            let cancelled = Arc::clone(&readers.cancelled);
            readers.threads.push(thread::spawn(move || {
                let result = read_stream(stream, is_stdout, limit, &cancelled);
                let _ = sender.send((is_stdout, limit, result));
            }));
        }
        drop(sender);
        let mut stdout = Vec::new();
        let mut remaining_streams = 2;
        while remaining_streams > 0 {
            check_interruption()?;
            let remaining = deadline.saturating_duration_since(Instant::now());
            match receiver.recv_timeout(remaining.min(Duration::from_millis(25))) {
                Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() < deadline => continue,
                Ok((is_stdout, limit, Ok(bytes))) if bytes.len() <= limit => {
                    if !is_stdout && !bytes.is_empty() {
                        return Err(transport(
                            "The selected tool wrote unexpected stderr output.",
                        ));
                    }
                    if is_stdout {
                        stdout = bytes;
                    }
                }
                Ok((_, _, Ok(_))) => {
                    return Err(transport(
                        "The selected tool output exceeds the transport size budget.",
                    ));
                }
                Ok((_, _, Err(message))) => return Err(transport(message)),
                Err(_) => return Err(deadline_error()),
            }
            remaining_streams -= 1;
        }
        // Closing both streams does not exempt a live tool from the execution deadline.
        let status = loop {
            check_interruption()?;
            match child.child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(5)),
                Ok(None) => return Err(deadline_error()),
                Err(error) => {
                    return Err(execution_error(format!(
                        "Cannot wait for selected tool: {error}"
                    )));
                }
            }
        };
        let code = status.code().ok_or_else(|| {
            execution_error("The selected tool was terminated without an exit code.")
        })?;
        Ok(ToolOutput {
            stdout,
            status: code,
            child,
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::fs;

        fn descendant_is_dead(pid: &str) -> bool {
            let output = Command::new("ps")
                .args(["-p", pid, "-o", "stat="])
                .output()
                .unwrap();
            let status = String::from_utf8(output.stdout).unwrap();
            // A terminated orphan may briefly await reaping by init on Linux.
            status.trim().is_empty() || status.trim().starts_with('Z')
        }

        fn rejects_and_terminates_descendant(
            action: &str,
            expected_id: &str,
            detached_pipes: bool,
        ) {
            let directory = tempfile::tempdir().unwrap();
            let pid_path = directory.path().join("descendant.pid");
            let script = directory.path().join("tool.sh");
            fs::write(
                &script,
                format!(
                    "sleep 60 {} &\ndescendant=$!\nprintf '%s' \"$descendant\" > \"$1\"\n{action}\n",
                    if detached_pipes { ">/dev/null 2>&1" } else { "" }
                ),
            )
            .unwrap();
            let mut command = Command::new("sh");
            command.arg(&script).arg(&pid_path);
            let started = Instant::now();
            let error =
                capture(&mut command, Duration::from_secs(2), DEFAULT_STDOUT_LIMIT).unwrap_err();
            assert_eq!(error.id, expected_id, "{}", error.message);
            assert!(started.elapsed() < Duration::from_secs(5));
            let pid = fs::read_to_string(pid_path).unwrap();
            let deadline = Instant::now() + Duration::from_secs(3);
            while !descendant_is_dead(&pid) && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(10));
            }
            assert!(
                descendant_is_dead(&pid),
                "Descendant {pid} survived tool cleanup"
            );
        }

        #[test]
        fn deadline_removes_child_owned_snapshots() {
            let root = tempfile::tempdir().unwrap();
            let marker = root.path().join("temporary-path");
            let mut command = Command::new("sh");
            command
                .args([
                    "-c",
                    r#"
                mkdir "$TMPDIR/qlirgo-snapshot-test" || exit 2
                echo source > "$TMPDIR/qlirgo-snapshot-test/source.qli"
                printf '%s' "$TMPDIR" > "$1"
                sleep 60
            "#,
                    "sh",
                ])
                .arg(&marker);
            let failure =
                capture(&mut command, Duration::from_secs(2), DEFAULT_STDOUT_LIMIT).unwrap_err();
            assert_eq!(failure.id, "tool_execution");
            let path = std::path::PathBuf::from(fs::read_to_string(marker).unwrap());
            assert!(!path.exists(), "Child state survived: {path:?}");
        }

        #[test]
        fn timeout_terminates_descendants_holding_output_pipes() {
            rejects_and_terminates_descendant("wait", "tool_execution", false);
        }

        #[test]
        fn timeout_terminates_descendants_after_the_direct_child_exits() {
            rejects_and_terminates_descendant("exit 0", "tool_execution", false);
        }

        #[test]
        fn closing_output_pipes_does_not_exempt_a_live_process_group() {
            rejects_and_terminates_descendant("exec >/dev/null 2>&1\nwait", "tool_execution", true);
        }

        #[test]
        fn oversized_output_terminates_descendants() {
            rejects_and_terminates_descendant(
                "dd if=/dev/zero bs=1048576 count=5 2>/dev/null\nwait",
                "invalid_tool_response",
                false,
            );
        }

        #[test]
        fn unexpected_stderr_terminates_descendants_without_waiting_for_eof() {
            rejects_and_terminates_descendant(
                "printf unexpected >&2\nwait",
                "invalid_tool_response",
                false,
            );
        }

        #[test]
        fn normal_tool_stdout_and_exit_status_are_preserved() {
            let mut command = Command::new("sh");
            command.args(["-c", "printf response; exit 1"]);
            let output =
                capture(&mut command, Duration::from_secs(2), DEFAULT_STDOUT_LIMIT).unwrap();
            assert_eq!(output.stdout, b"response");
            assert_eq!(output.status, 1);
            output.accept();
        }
    }
}
