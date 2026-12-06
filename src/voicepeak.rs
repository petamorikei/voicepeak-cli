//! Running the VOICEPEAK command.
//!
//! VOICEPEAK 1.2.x fails in a few known ways, handled here:
//! - It sometimes crashes with SIGSEGV ~0.3 s after launch, before writing anything: retried.
//! - It sometimes never exits after writing the whole file: the file is used once its headers are
//!   finalized, and the process is killed.
//! - Invalid arguments make it exit with an error code, and an unknown narrator or emotion makes
//!   it abort (SIGABRT): these fail immediately, since retrying gives the same result.
//!
//! It writes the samples progressively and rewrites the WAV headers last, so the samples are
//! passed on while the file grows. The output for the same input is identical on every run, so a
//! retry skips samples that were already passed on.

use anyhow::{Context as _, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::wav::{self, DataChunk, PcmFormat};

pub const VOICEPEAK_PATH: &str = "/Applications/voicepeak.app/Contents/MacOS/voicepeak";

const MAX_ATTEMPTS: usize = 10;
/// Time allowed for one VOICEPEAK run to finish writing its output.
const TIMEOUT: Duration = Duration::from_secs(15);
/// How long to wait for VOICEPEAK to exit by itself after its output is complete.
const EXIT_GRACE: Duration = Duration::from_millis(500);
const POLL_INTERVAL: Duration = Duration::from_millis(10);

pub const SPEED_RANGE: std::ops::RangeInclusive<i32> = 50..=200;
pub const PITCH_RANGE: std::ops::RangeInclusive<i32> = -300..=300;

/// Checks that VOICEPEAK can be run here.
pub fn check_voicepeak() -> Result<()> {
    if !cfg!(target_os = "macos") {
        bail!("vpsay is only supported on macOS");
    }
    if !Path::new(VOICEPEAK_PATH).exists() {
        bail!(
            "VOICEPEAK is not installed. Please install VOICEPEAK from the official website.\nExpected path: {VOICEPEAK_PATH}"
        );
    }
    Ok(())
}

/// Voice parameters. `speed` and `pitch` are passed to VOICEPEAK; `volume` is applied by vpsay.
/// `None` keeps the default value.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct VoiceParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pitch: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<f32>,
}

impl VoiceParams {
    /// Fills unset values in `self` with values from `base`.
    pub fn or(self, base: Self) -> Self {
        Self {
            speed: self.speed.or(base.speed),
            pitch: self.pitch.or(base.pitch),
            volume: self.volume.or(base.volume),
        }
    }

    pub fn validate(&self) -> Result<()> {
        for (name, value, range) in [
            ("speed", self.speed, SPEED_RANGE),
            ("pitch", self.pitch, PITCH_RANGE),
        ] {
            if let Some(v) = value
                && !range.contains(&v)
            {
                bail!(
                    "--{name} must be between {} and {}, got {v}",
                    range.start(),
                    range.end()
                );
            }
        }
        if let Some(v) = self.volume
            && !(v.is_finite() && v >= 0.0)
        {
            bail!("--volume must be a finite number above 0 (or greater), got {v}");
        }
        Ok(())
    }

    /// Short description of the parameters that are set, e.g. "speed=120, pitch=30".
    pub fn describe(&self) -> String {
        let mut parts = Vec::new();
        if let Some(v) = self.speed {
            parts.push(format!("speed={v}"));
        }
        if let Some(v) = self.pitch {
            parts.push(format!("pitch={v}"));
        }
        if let Some(v) = self.volume {
            parts.push(format!("volume={v}"));
        }
        parts.join(", ")
    }
}

/// A voice to synthesize with.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Voice {
    pub narrator: String,
    /// Emotion expression such as "happy=50,sad=50"; empty for none.
    pub emotion: String,
    pub params: VoiceParams,
}

impl Voice {
    fn command(&self, text: &str, out: &Path) -> Command {
        let mut command = Command::new(VOICEPEAK_PATH);
        command
            .arg("-s")
            .arg(text)
            .arg("-n")
            .arg(&self.narrator)
            .arg("-o")
            .arg(out);
        if !self.emotion.is_empty() {
            command.arg("-e").arg(&self.emotion);
        }
        if let Some(speed) = self.params.speed {
            command.arg("--speed").arg(speed.to_string());
        }
        if let Some(pitch) = self.params.pitch {
            command.arg("--pitch").arg(pitch.to_string());
        }
        command
    }

    /// Synthesizes `text` (at most 140 characters), passing the samples to `sink` while VOICEPEAK
    /// is still writing them. Retries when VOICEPEAK crashes or times out.
    pub fn synthesize(
        &self,
        text: &str,
        verbose: bool,
        sink: &mut dyn FnMut(PcmFormat, &[u8]) -> Result<()>,
    ) -> Result<()> {
        let _lock = acquire_lock()?;
        let dir = tempfile::tempdir()?;
        let mut delivered = 0;
        let mut last_error = String::new();

        for attempt in 1..=MAX_ATTEMPTS {
            let out = dir.path().join(format!("attempt{attempt}.wav"));
            let command = self.command(text, &out);
            match run_synthesis(command, &out, verbose, &mut delivered, sink) {
                Ok(()) => return Ok(()),
                Err(Failure::Fatal(e)) => return Err(e),
                Err(Failure::Retry(reason)) => {
                    if attempt < MAX_ATTEMPTS {
                        let delay = retry_delay(attempt);
                        if verbose {
                            eprintln!(
                                "VOICEPEAK failed ({reason}; attempt {attempt}/{MAX_ATTEMPTS}), retrying in {:.1} seconds...",
                                delay.as_secs_f64()
                            );
                        }
                        thread::sleep(delay);
                    }
                    last_error = reason;
                }
            }
        }
        bail!("VOICEPEAK failed after {MAX_ATTEMPTS} attempts: {last_error}")
    }
}

/// Returns VOICEPEAK's narrator list.
pub fn list_narrators() -> Result<String> {
    Ok(run_listing(&["--list-narrator"])?.0)
}

/// Returns the emotions of `narrator`.
pub fn list_emotions(narrator: &str) -> Result<String> {
    // VOICEPEAK prints "Invalid voice" for an unknown narrator.
    let unknown =
        || anyhow!("Unknown narrator: {narrator}. Use --list-narrator to see available voices.");
    match run_listing(&["--list-emotion", narrator]) {
        Ok((stdout, stderr))
            if stdout.contains("Invalid voice") || stderr.contains("Invalid voice") =>
        {
            Err(unknown())
        }
        Ok((stdout, _)) => Ok(stdout),
        Err(e) if format!("{e:#}").contains("Invalid voice") => Err(unknown()),
        Err(e) => Err(e),
    }
}

enum Failure {
    /// Worth retrying: VOICEPEAK crashed or hung before finishing.
    Retry(String),
    /// Retrying gives the same result, or the caller stopped.
    Fatal(anyhow::Error),
}

/// Exponential backoff: 0.5s, 1s, 2s, 4s, then capped at 5s.
/// VOICEPEAK usually crashes right after launch, so a short first wait is enough.
fn retry_delay(attempt: usize) -> Duration {
    const BASE_MS: u64 = 500;
    const MAX_MS: u64 = 5000;
    let exponent = attempt.saturating_sub(1).min(16) as u32;
    Duration::from_millis((BASE_MS << exponent).min(MAX_MS))
}

fn lock_file_path() -> Result<PathBuf> {
    let config_dir = dirs::config_dir().context("Could not determine config directory")?;
    Ok(config_dir.join("vpsay").join("vpsay.lock"))
}

/// Takes the lock that keeps VOICEPEAK runs from overlapping: concurrent runs fail.
fn acquire_lock() -> Result<File> {
    let path = lock_file_path()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .with_context(|| format!("Failed to open {}", path.display()))?;
    file.lock()?;
    Ok(file)
}

/// A running VOICEPEAK process. Killed on drop unless it has been waited for.
struct Process {
    child: Child,
    stdout: Option<JoinHandle<Vec<u8>>>,
    stderr: Option<JoinHandle<Vec<u8>>>,
    exited: bool,
}

impl Process {
    fn spawn(mut command: Command) -> Result<Self> {
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("Failed to start VOICEPEAK")?;
        let drain = |pipe: Option<Box<dyn Read + Send>>| {
            pipe.map(|mut pipe| {
                thread::spawn(move || {
                    let mut buf = Vec::new();
                    let _ = pipe.read_to_end(&mut buf);
                    buf
                })
            })
        };
        let stdout = drain(child.stdout.take().map(|p| Box::new(p) as _));
        let stderr = drain(child.stderr.take().map(|p| Box::new(p) as _));
        Ok(Self {
            child,
            stdout,
            stderr,
            exited: false,
        })
    }

    fn try_wait(&mut self) -> Result<Option<ExitStatus>> {
        let status = self.child.try_wait()?;
        self.exited |= status.is_some();
        Ok(status)
    }

    fn kill(&mut self) {
        if !self.exited {
            let _ = self.child.kill();
            let _ = self.child.wait();
            self.exited = true;
        }
    }

    /// Collects stdout and stderr. Call only after the process has exited or been killed.
    fn output(&mut self) -> (String, String) {
        let join = |handle: Option<JoinHandle<Vec<u8>>>| {
            handle
                .and_then(|h| h.join().ok())
                .map(|buf| String::from_utf8_lossy(&buf).into_owned())
                .unwrap_or_default()
        };
        (join(self.stdout.take()), join(self.stderr.take()))
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.kill();
    }
}

/// Classifies how VOICEPEAK ended when it did not produce a complete file.
fn classify_exit(status: ExitStatus, stderr: &str) -> Failure {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt as _;
        if let Some(signal) = status.signal() {
            if signal == libc::SIGABRT {
                return Failure::Fatal(anyhow!(
                    "VOICEPEAK aborted. Check the narrator name (--list-narrator) and the emotion names (--list-emotion <NARRATOR>)"
                ));
            }
            return Failure::Retry(format!("crashed with signal {signal}"));
        }
    }
    match status.code() {
        Some(0) | None => Failure::Retry("exited without finishing the audio file".into()),
        Some(code) => {
            let message = relevant_lines(stderr);
            Failure::Fatal(if message.is_empty() {
                anyhow!("VOICEPEAK exited with code {code}")
            } else {
                anyhow!("VOICEPEAK exited with code {code}: {message}")
            })
        }
    }
}

/// VOICEPEAK's output without its fixed startup noise.
fn relevant_lines(output: &str) -> String {
    output
        .lines()
        .filter(|line| {
            !line.contains("UserApplication Folder") && *line != "iconv_open is not supported"
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn print_output(stdout: &str, stderr: &str) {
    for text in [stdout, stderr] {
        let text = relevant_lines(text);
        if !text.is_empty() {
            eprintln!("{text}");
        }
    }
}

/// Runs VOICEPEAK once, streaming the samples it writes to `sink`. `delivered` counts the sample
/// bytes passed to `sink` so far, including earlier attempts, which are not passed again.
fn run_synthesis(
    command: Command,
    out: &Path,
    verbose: bool,
    delivered: &mut usize,
    sink: &mut dyn FnMut(PcmFormat, &[u8]) -> Result<()>,
) -> Result<(), Failure> {
    let mut process = Process::spawn(command).map_err(Failure::Fatal)?;
    let mut reader = OutputReader::new(out.to_path_buf());
    let started = Instant::now();
    let mut finished_at = None;

    loop {
        // Check for exit before reading, so that everything written before the exit is read.
        let status = process
            .try_wait()
            .map_err(|e| Failure::Fatal(e.context("Failed to wait for VOICEPEAK")))?;

        let frames = reader
            .poll()
            .map_err(|e| Failure::Retry(format!("unreadable output: {e:#}")))?;
        if let Some((format, pcm, offset)) = frames {
            // Skip what an earlier attempt already passed on.
            let skip = delivered.saturating_sub(offset).min(pcm.len());
            if skip < pcm.len() {
                sink(format, &pcm[skip..]).map_err(Failure::Fatal)?;
            }
            *delivered = (*delivered).max(offset + pcm.len());
        }

        if let Some(status) = status {
            let (stdout, stderr) = process.output();
            if verbose {
                print_output(&stdout, &stderr);
            }
            if reader.finished {
                return Ok(());
            }
            return Err(classify_exit(status, &stderr));
        }

        if reader.finished {
            let since = *finished_at.get_or_insert_with(Instant::now);
            if since.elapsed() >= EXIT_GRACE {
                // VOICEPEAK sometimes never exits after writing the file.
                process.kill();
                if verbose {
                    eprintln!("VOICEPEAK did not exit after writing the audio; stopped it");
                }
                return Ok(());
            }
        } else if started.elapsed() >= TIMEOUT {
            process.kill();
            return Err(Failure::Retry(format!(
                "timed out after {} seconds",
                TIMEOUT.as_secs()
            )));
        }
        thread::sleep(POLL_INTERVAL);
    }
}

/// Reads the WAV file VOICEPEAK is writing, returning new whole sample frames as they appear.
struct OutputReader {
    path: PathBuf,
    file: Option<File>,
    data: Option<DataChunk>,
    /// Sample bytes read so far (whole frames only).
    read: usize,
    finished: bool,
}

impl OutputReader {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            file: None,
            data: None,
            read: 0,
            finished: false,
        }
    }

    /// Returns the frames written since the last call, with their offset in the sample data.
    fn poll(&mut self) -> Result<Option<(PcmFormat, Vec<u8>, usize)>> {
        if self.finished {
            return Ok(None);
        }
        if self.file.is_none() {
            match File::open(&self.path) {
                Ok(file) => self.file = Some(file),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(e) => return Err(e.into()),
            }
        }
        let file = self.file.as_mut().expect("opened above");
        let len = file.metadata()?.len() as usize;

        let header_len = self.data.map_or(len.min(4096), |d| d.offset);
        let mut header = vec![0; header_len];
        file.seek(SeekFrom::Start(0))?;
        file.read_exact(&mut header)?;
        // Scan every time: the data size in the header changes when VOICEPEAK finishes.
        let Some(current) = wav::scan(&header)? else {
            return Ok(None);
        };
        let data = *self.data.get_or_insert(current);
        let align = data.format.block_align();
        if align == 0 {
            bail!("Invalid WAV format: {:?}", data.format);
        }

        // Decide whether the file is complete before reading, using the same length.
        let finished = wav::is_finished(&header[..data.offset], len)?;
        let available = if finished {
            current.declared_size
        } else {
            len.saturating_sub(data.offset)
        };
        let end = available / align * align;
        if finished {
            self.finished = true;
        }
        if end <= self.read {
            return Ok(None);
        }

        let mut pcm = vec![0; end - self.read];
        file.seek(SeekFrom::Start((data.offset + self.read) as u64))?;
        file.read_exact(&mut pcm)?;
        let offset = self.read;
        self.read = end;
        Ok(Some((data.format, pcm, offset)))
    }
}

/// Runs a VOICEPEAK listing command and returns its stdout and stderr, retrying crashes and hangs.
fn run_listing(args: &[&str]) -> Result<(String, String)> {
    let _lock = acquire_lock()?;
    let mut last_error = String::new();

    for attempt in 1..=MAX_ATTEMPTS {
        let mut command = Command::new(VOICEPEAK_PATH);
        command.args(args);
        let mut process = Process::spawn(command)?;
        let started = Instant::now();

        let failure = loop {
            if let Some(status) = process.try_wait()? {
                let (stdout, stderr) = process.output();
                if status.success() {
                    return Ok((stdout, stderr));
                }
                break classify_exit(status, &stderr);
            }
            if started.elapsed() >= TIMEOUT {
                process.kill();
                break Failure::Retry(format!("timed out after {} seconds", TIMEOUT.as_secs()));
            }
            thread::sleep(POLL_INTERVAL);
        };

        match failure {
            Failure::Fatal(e) => return Err(e),
            Failure::Retry(reason) => {
                if attempt < MAX_ATTEMPTS {
                    thread::sleep(retry_delay(attempt));
                }
                last_error = reason;
            }
        }
    }
    bail!("VOICEPEAK failed after {MAX_ATTEMPTS} attempts: {last_error}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    #[test]
    fn retry_delay_grows_and_caps() {
        let delays: Vec<u64> = (1..=6).map(|a| retry_delay(a).as_millis() as u64).collect();
        assert_eq!(delays, [500, 1000, 2000, 4000, 5000, 5000]);
    }

    #[test]
    fn validate_checks_ranges() {
        let ok = VoiceParams {
            speed: Some(50),
            pitch: Some(-300),
            volume: Some(0.0),
        };
        assert!(ok.validate().is_ok());
        for bad in [
            VoiceParams {
                speed: Some(201),
                ..Default::default()
            },
            VoiceParams {
                pitch: Some(301),
                ..Default::default()
            },
            VoiceParams {
                volume: Some(f32::NAN),
                ..Default::default()
            },
            VoiceParams {
                volume: Some(-0.5),
                ..Default::default()
            },
        ] {
            assert!(bad.validate().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn command_passes_only_given_options() {
        let voice = Voice {
            narrator: "Natsuki Karin".into(),
            emotion: String::new(),
            params: VoiceParams {
                speed: Some(120),
                ..Default::default()
            },
        };
        let command = voice.command("こんにちは", Path::new("/tmp/out.wav"));
        let args: Vec<_> = command.get_args().map(|a| a.to_str().unwrap()).collect();
        assert_eq!(
            args,
            [
                "-s",
                "こんにちは",
                "-n",
                "Natsuki Karin",
                "-o",
                "/tmp/out.wav",
                "--speed",
                "120"
            ]
        );
    }

    /// Simulates VOICEPEAK writing a file: header with data size 0, samples in pieces, then the
    /// final headers.
    #[test]
    fn reader_streams_a_growing_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.wav");
        let format = PcmFormat {
            channels: 1,
            sample_rate: 48000,
            bits_per_sample: 16,
        };
        let mut reader = OutputReader::new(path.clone());
        assert_eq!(reader.poll().unwrap(), None);

        let complete = wav::encode(format, &[1, 2, 3, 4, 5, 6]).unwrap();
        let mut header = complete[..44].to_vec();
        header[4..8].copy_from_slice(&36u32.to_le_bytes());
        header[40..44].copy_from_slice(&0u32.to_le_bytes());

        let mut file = File::create(&path).unwrap();
        file.write_all(&header).unwrap();
        assert_eq!(reader.poll().unwrap(), None);
        assert!(!reader.finished);

        // An odd byte count: only the whole frame is returned.
        file.write_all(&[1, 2, 3]).unwrap();
        assert_eq!(reader.poll().unwrap(), Some((format, vec![1, 2], 0)));

        // The rest of the samples and the final headers are written between two polls:
        // the sizes must come from the rewritten header, not the one first seen.
        file.write_all(&[4, 5, 6]).unwrap();
        file.seek(SeekFrom::Start(0)).unwrap();
        file.write_all(&complete[..44]).unwrap();
        assert_eq!(reader.poll().unwrap(), Some((format, vec![3, 4, 5, 6], 2)));
        assert!(reader.finished);
        assert_eq!(reader.poll().unwrap(), None);
    }
}
