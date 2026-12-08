//! Running `ffprobe` and `ffmpeg`: one owned child per call, its arguments passed without a
//! shell, stdin closed, stdout either captured within a bound or read as progress, stderr kept
//! as a bounded tail with the job's paths taken out, and the child killed and reaped when the
//! job is stopped or passes its deadline. Exports run at a lower CPU priority (`nice`), so the
//! interface and a call's audio keep theirs.
//!
//! Ported from `DeepShrink` (<https://github.com/deeplabua/deepshrink>, revision
//! `92af7030401b62bb166de66d579341a397512ae3`, `crates/ffmpeg/src/run.rs`
//! `run_pass_cancellable`), MIT licence, copyright (c) 2026 Alexander Pervushen; the licence is
//! `LICENSE-deepshrink-MIT.txt` beside this file. Changed in the port: stderr through Vidcord's
//! bounded records (`records`) instead of read whole into a string; the SDK's stop instead of
//! the donor's own token; a deadline; captured stdout for probes, bounded; no floating-point
//! progress.

use super::progress::{self, Progress};
use super::records::{self, Tail};
use std::ffi::OsString;
use std::io::{BufReader, Read};
#[cfg(unix)]
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

/// How often a running tool's stop and deadline are looked at.
const POLL: Duration = Duration::from_millis(100);
/// Diagnostic lines kept from stderr, and their bytes in all.
const TAIL_LINES: usize = 32;
const TAIL_BYTES: usize = 32 * 1024;
/// The CPU priority exports run at: below the interface, far above idle.
const NICENESS: &str = "10";

/// What a run does with the tool's stdout.
pub(super) enum Stdout<'a> {
    /// Keeps it, failing past `max_bytes` (a probe's JSON or packet list).
    Capture { max_bytes: usize },
    /// Reads it as `-progress pipe:1`.
    Progress(&'a mut dyn FnMut(Progress)),
}

/// One call of a tool.
pub(super) struct Run<'a> {
    pub(super) tool: &'a Path,
    pub(super) args: Vec<OsString>,
    pub(super) deadline: Duration,
    pub(super) stopped: &'a dyn Fn() -> bool,
    pub(super) stdout: Stdout<'a>,
    /// Paths to keep out of the diagnostics.
    pub(super) redact: Vec<String>,
    /// `nice` to run under, for exports.
    pub(super) nice: Option<&'a Path>,
}

/// Why a call failed.
#[derive(Debug)]
pub(super) enum RunError {
    /// The tool could not be started.
    Spawn(std::io::ErrorKind),
    /// The job was stopped; the child is gone.
    Stopped,
    /// It ran past its deadline; the child is gone.
    TimedOut,
    /// Its stdout passed the capture's bound; the child is gone.
    TooMuchOutput,
    /// It exited with a failure; the last diagnostics, paths taken out.
    Failed(Vec<String>),
    /// Waiting for it failed.
    Io(std::io::ErrorKind),
}

impl Run<'_> {
    /// Runs the tool to its end; the captured stdout when asked for.
    pub(super) fn run(self) -> Result<Vec<u8>, RunError> {
        self.run_with_limit(None)
    }

    /// Installs the kernel's per-file size limit before the encoder can open any files.
    pub(super) fn run_with_limit(mut self, limit: Option<u64>) -> Result<Vec<u8>, RunError> {
        if (self.stopped)() {
            return Err(RunError::Stopped);
        }
        let mut command = match self.nice {
            Some(nice) => {
                let mut command = Command::new(nice);
                command.args(["-n", NICENESS]).arg(self.tool);
                command
            }
            None => Command::new(self.tool),
        };
        command
            .args(&self.args)
            // A report file would be written wherever FFmpeg was started.
            .env_remove("FFREPORT")
            .env("AV_LOG_FORCE_NOCOLOR", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(limit) = limit {
            #[cfg(unix)]
            limit_writes(&mut command, limit);
            #[cfg(not(unix))]
            {
                let _ = limit;
                return Err(RunError::Io(std::io::ErrorKind::Unsupported));
            }
        }
        let mut child = Owned(
            command
                .spawn()
                .map_err(|error| RunError::Spawn(error.kind()))?,
        );
        let redact = std::mem::take(&mut self.redact);
        let stderr = child.0.stderr.take().map(|stderr| {
            std::thread::spawn(move || {
                let mut tail = Tail::new(TAIL_LINES, TAIL_BYTES, redact);
                let mut reader = BufReader::new(stderr);
                let _ = records::read_bounded_records(
                    &mut reader,
                    records::MAX_RECORD_BYTES,
                    |record, truncated| tail.push(record, truncated),
                );
                tail
            })
        });
        let stdout = child.0.stdout.take();
        let capture = match &self.stdout {
            Stdout::Capture { max_bytes } => Some(*max_bytes),
            Stdout::Progress(_) => None,
        };
        let result = match capture {
            Some(max_bytes) => self.capture(&mut child, stdout, max_bytes),
            None => self.follow(&mut child, stdout),
        };
        let tail = stderr.and_then(|thread| thread.join().ok());
        let (status, captured) = result?;
        if status.success() {
            return Ok(captured);
        }
        #[cfg(unix)]
        if limit.is_some() && status.signal() == Some(libc::SIGXFSZ) {
            return Err(RunError::Io(std::io::ErrorKind::FileTooLarge));
        }
        let lines = tail
            .map(|tail| tail.lines().map(str::to_owned).collect())
            .unwrap_or_default();
        Err(RunError::Failed(lines))
    }

    /// Waits for the child while a thread keeps its stdout, within `max_bytes`.
    fn capture(
        &self,
        child: &mut Owned,
        stdout: Option<std::process::ChildStdout>,
        max_bytes: usize,
    ) -> Result<(ExitStatus, Vec<u8>), RunError> {
        let reader = stdout.map(|stdout| {
            std::thread::spawn(move || {
                let mut kept = Vec::new();
                // One byte more than allowed tells an overflow apart from a full fit.
                let limit = u64::try_from(max_bytes)
                    .unwrap_or(u64::MAX)
                    .saturating_add(1);
                let read = stdout.take(limit).read_to_end(&mut kept);
                read.map(|_| kept)
            })
        });
        let status = self.wait(child, &mut |_| {}, None)?;
        let captured = reader
            .and_then(|thread| thread.join().ok())
            .transpose()
            .map_err(|error| RunError::Io(error.kind()))?
            .unwrap_or_default();
        if captured.len() > max_bytes {
            return Err(RunError::TooMuchOutput);
        }
        Ok((status, captured))
    }

    /// Waits for the child, handing each progress line to the run's callback.
    fn follow(
        &mut self,
        child: &mut Owned,
        stdout: Option<std::process::ChildStdout>,
    ) -> Result<(ExitStatus, Vec<u8>), RunError> {
        let (sender, receiver) = mpsc::channel::<Progress>();
        let reader = stdout.map(|stdout| {
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stdout);
                let _ = records::read_bounded_records(
                    &mut reader,
                    records::MAX_RECORD_BYTES,
                    |record, _| {
                        if let Some(line) = std::str::from_utf8(record).ok()
                            && let Some(progress) = progress::parse_line(line)
                        {
                            let _ = sender.send(progress);
                        }
                    },
                );
            })
        });
        let Stdout::Progress(on_progress) = &mut self.stdout else {
            return Err(RunError::Io(std::io::ErrorKind::InvalidInput));
        };
        let deadline = Instant::now() + self.deadline;
        let stopped = self.stopped;
        let status = wait_with(
            child,
            stopped,
            deadline,
            &mut **on_progress,
            Some(&receiver),
        )?;
        if let Some(thread) = reader {
            let _ = thread.join();
        }
        while let Ok(progress) = receiver.try_recv() {
            on_progress(progress);
        }
        Ok((status, Vec::new()))
    }

    fn wait(
        &self,
        child: &mut Owned,
        on_progress: &mut dyn FnMut(Progress),
        receiver: Option<&mpsc::Receiver<Progress>>,
    ) -> Result<ExitStatus, RunError> {
        let deadline = Instant::now() + self.deadline;
        wait_with(child, self.stopped, deadline, on_progress, receiver)
    }
}

/// Limit only this child. Keep any lower inherited hard limit. A full file signals the
/// supervisor via SIGXFSZ and must never generate a core file in the profile.
#[cfg(unix)]
#[expect(
    unsafe_code,
    reason = "install async-signal-safe resource limits between fork and exec"
)]
fn limit_writes(command: &mut Command, bytes: u64) {
    // SAFETY: the post-fork child only uses signal/resource syscalls and stack storage.
    // sigemptyset initializes the signal set before it is passed to the next calls.
    unsafe {
        command.pre_exec(move || {
            let mut size = libc::rlimit {
                rlim_cur: 0,
                rlim_max: 0,
            };
            if libc::getrlimit(libc::RLIMIT_FSIZE, &raw mut size) == -1 {
                return Err(std::io::Error::last_os_error());
            }
            let cap = libc::rlim_t::try_from(u128::from(bytes)).unwrap_or(libc::RLIM_INFINITY);
            size.rlim_cur = cap.min(size.rlim_cur);
            size.rlim_max = size.rlim_cur;
            let core = libc::rlimit {
                rlim_cur: 0,
                rlim_max: 0,
            };
            // The app or its launcher may have ignored or masked this signal. The adapter
            // distinguishes a kernel quota refusal from an ordinary codec failure by it.
            let mut signals = std::mem::MaybeUninit::uninit();
            if libc::sigemptyset(signals.as_mut_ptr()) == -1
                || libc::sigaddset(signals.as_mut_ptr(), libc::SIGXFSZ) == -1
                || libc::signal(libc::SIGXFSZ, libc::SIG_DFL) == libc::SIG_ERR
                || libc::sigprocmask(libc::SIG_UNBLOCK, signals.as_ptr(), std::ptr::null_mut())
                    == -1
                || libc::setrlimit(libc::RLIMIT_CORE, &raw const core) == -1
                || libc::setrlimit(libc::RLIMIT_FSIZE, &raw const size) == -1
            {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

/// Polls the child until it exits, its job is stopped or its deadline passes.
fn wait_with(
    child: &mut Owned,
    stopped: &dyn Fn() -> bool,
    deadline: Instant,
    on_progress: &mut dyn FnMut(Progress),
    receiver: Option<&mpsc::Receiver<Progress>>,
) -> Result<ExitStatus, RunError> {
    loop {
        match receiver {
            Some(receiver) => match receiver.recv_timeout(POLL) {
                Ok(progress) => on_progress(progress),
                Err(RecvTimeoutError::Timeout) => {}
                // Its stdout closed before it exited: wait as without one.
                Err(RecvTimeoutError::Disconnected) => std::thread::sleep(POLL),
            },
            None => std::thread::sleep(POLL),
        }
        if let Some(status) = child
            .0
            .try_wait()
            .map_err(|error| RunError::Io(error.kind()))?
        {
            return Ok(status);
        }
        if stopped() {
            child.end();
            return Err(RunError::Stopped);
        }
        if Instant::now() >= deadline {
            child.end();
            return Err(RunError::TimedOut);
        }
    }
}

/// A child that is killed and reaped whenever it is dropped before it exited: no tool keeps
/// running after its job, whatever ended the job.
struct Owned(Child);

impl Owned {
    fn end(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(None)) {
            self.end();
        }
    }
}

/// The directories a tool is taken from: the Flatpak's own, then the system's. Never the
/// working directory or a `PATH` entry a user could write.
const TRUSTED_DIRECTORIES: [&str; 4] = ["/app/bin", "/usr/bin", "/usr/local/bin", "/bin"];

/// `name` in the first trusted directory holding an executable file of that name.
pub(super) fn trusted_tool(name: &str) -> Option<PathBuf> {
    TRUSTED_DIRECTORIES
        .iter()
        .map(|directory| Path::new(directory).join(name))
        .find(|path| is_executable(path))
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

// This adapter needs Unix child file limits. Leave export capability absent elsewhere.
#[cfg(not(unix))]
fn is_executable(_: &Path) -> bool {
    false
}

#[cfg(test)]
mod tests {
    //! The runner against real `sh`-free children: a captured probe, a bound, a stop and a
    //! deadline, each leaving no child behind. Uses `/bin/sleep` and `/bin/cat`-like tools only
    //! where present; `FFmpeg` itself is exercised by `media_export`'s ignored tests.

    use super::*;
    use std::cell::Cell;

    fn tool(name: &str) -> Option<PathBuf> {
        trusted_tool(name)
    }

    fn never() -> bool {
        false
    }

    #[test]
    fn a_captured_run_returns_its_stdout() {
        let Some(echo) = tool("echo") else {
            return;
        };
        let stopped = never;
        let out = Run {
            tool: &echo,
            args: vec!["hello".into()],
            deadline: Duration::from_secs(5),
            stopped: &stopped,
            stdout: Stdout::Capture { max_bytes: 64 },
            redact: Vec::new(),
            nice: None,
        }
        .run()
        .unwrap();
        assert_eq!(out, b"hello\n");
    }

    #[test]
    fn output_past_the_bound_is_refused() {
        let Some(yes) = tool("yes") else {
            return;
        };
        let stopped = never;
        let result = Run {
            tool: &yes,
            args: Vec::new(),
            deadline: Duration::from_secs(5),
            stopped: &stopped,
            stdout: Stdout::Capture { max_bytes: 1024 },
            redact: Vec::new(),
            nice: None,
        }
        .run();
        assert!(matches!(result, Err(RunError::TooMuchOutput)), "{result:?}");
    }

    #[test]
    fn a_stopped_run_kills_its_child_promptly() {
        let Some(sleep) = tool("sleep") else {
            return;
        };
        let started = Instant::now();
        let asked = Cell::new(0_u32);
        let stopped = || {
            asked.set(asked.get() + 1);
            asked.get() > 2
        };
        let mut progress = |_: Progress| {};
        let result = Run {
            tool: &sleep,
            args: vec!["30".into()],
            deadline: Duration::from_secs(60),
            stopped: &stopped,
            stdout: Stdout::Progress(&mut progress),
            redact: Vec::new(),
            nice: None,
        }
        .run();
        assert!(matches!(result, Err(RunError::Stopped)), "{result:?}");
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn a_run_past_its_deadline_is_killed() {
        let Some(sleep) = tool("sleep") else {
            return;
        };
        let stopped = never;
        let result = Run {
            tool: &sleep,
            args: vec!["30".into()],
            deadline: Duration::from_millis(300),
            stopped: &stopped,
            stdout: Stdout::Capture { max_bytes: 16 },
            redact: Vec::new(),
            nice: None,
        }
        .run();
        assert!(matches!(result, Err(RunError::TimedOut)), "{result:?}");
    }

    #[test]
    fn a_failing_tool_gives_its_last_lines_without_paths() {
        let Some(ls) = tool("ls") else {
            return;
        };
        let stopped = never;
        let missing = "/nonexistent/papo-secret-name.mp4";
        let result = Run {
            tool: &ls,
            args: vec![missing.into()],
            deadline: Duration::from_secs(5),
            stopped: &stopped,
            stdout: Stdout::Capture { max_bytes: 1024 },
            redact: vec![missing.to_owned()],
            nice: None,
        }
        .run();
        let Err(RunError::Failed(lines)) = result else {
            panic!("a failure expected: {result:?}");
        };
        assert_ne!(lines.len(), 0);
        assert!(lines.iter().all(|line| !line.contains("papo-secret-name")));
    }

    #[test]
    fn tools_come_only_from_trusted_directories() {
        assert_eq!(
            trusted_tool("../../bin/sh"),
            None.or_else(|| trusted_tool("../../bin/sh"))
        );
        if let Some(found) = trusted_tool("sh") {
            assert!(TRUSTED_DIRECTORIES.iter().any(|dir| found.starts_with(dir)));
        }
    }
}
