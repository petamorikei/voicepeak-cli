use anyhow::{Context as _, Result, bail};
use clap::Parser;
use std::io::{self, IsTerminal, Read};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::Instant;

use crate::config::{VoiceOverrides, list_presets, load_config};
use crate::player::{Player, check_mpv_available};
use crate::queue::Queue;
use crate::text_splitter::{MAX_CHARS, check_text_length, split_text};
use crate::voicepeak::{Voice, VoiceParams, check_voicepeak, list_emotions, list_narrators};
use crate::wav::{self, PcmFormat};

/// Silence inserted between chunks synthesized separately. VOICEPEAK leaves a shorter pause at
/// the end and start of each file than it does between sentences within one call.
const CHUNK_GAP_SECONDS: f32 = 0.3;

#[derive(Debug, Parser)]
#[command(
    name = "vpsay",
    version,
    about = "VOICEPEAK CLI wrapper with presets and auto-play"
)]
pub struct Cli {
    /// Text to say (or pipe from stdin)
    #[arg(value_name = "TEXT")]
    text: Option<String>,

    /// Text file to say
    #[arg(
        short = 't',
        long = "text",
        value_name = "FILE",
        conflicts_with = "text"
    )]
    file: Option<PathBuf>,

    /// Path of output WAV file (optional - will play with mpv if not specified)
    #[arg(short, long, value_name = "FILE")]
    out: Option<PathBuf>,

    /// Name of voice (use --list-narrator to see available voices)
    #[arg(short, long, value_name = "NAME")]
    narrator: Option<String>,

    /// Emotion expression (e.g., happy=50,sad=50)
    #[arg(short, long, value_name = "EXPR")]
    emotion: Option<String>,

    /// Use voice preset (use --list-presets to see available presets)
    #[arg(short, long, value_name = "NAME")]
    preset: Option<String>,

    /// Speed (50 - 200)
    #[arg(long, value_name = "VALUE", allow_negative_numbers = true)]
    speed: Option<i32>,

    /// Pitch (-300 - 300)
    #[arg(long, value_name = "VALUE", allow_negative_numbers = true)]
    pitch: Option<i32>,

    /// Volume scale (default 1.0)
    #[arg(long, value_name = "VALUE", allow_negative_numbers = true)]
    volume: Option<f32>,

    /// Print voice list
    #[arg(long)]
    list_narrator: bool,

    /// Print emotion list for given voice
    #[arg(long, value_name = "NARRATOR")]
    list_emotion: Option<String>,

    /// Print available presets
    #[arg(long)]
    list_presets: bool,

    /// Reject input longer than 140 characters instead of splitting it
    #[arg(long)]
    strict_length: bool,

    /// Wait until other playback finishes, playing in the order of invocation
    #[arg(long)]
    queue: bool,

    /// Run in background (return immediately)
    #[arg(long)]
    bg: bool,

    /// Enable verbose output (show VOICEPEAK messages and timings)
    #[arg(short, long)]
    verbose: bool,
}

impl Cli {
    fn overrides(&self) -> VoiceOverrides {
        VoiceOverrides {
            preset: self.preset.clone(),
            narrator: self.narrator.clone(),
            emotion: self.emotion.clone(),
            params: VoiceParams {
                speed: self.speed,
                pitch: self.pitch,
                volume: self.volume,
            },
        }
    }
}

pub fn run() -> Result<()> {
    let cli = Cli::parse();
    let config = load_config()?;

    if cli.list_presets {
        list_presets(&config);
        return Ok(());
    }

    check_voicepeak()?;
    if cli.list_narrator {
        print!("{}", list_narrators()?);
        return Ok(());
    }
    if let Some(narrator) = &cli.list_emotion {
        print!("{}", list_emotions(narrator)?);
        return Ok(());
    }

    let input_text = read_input(&cli)?;
    if cli.strict_length && !check_text_length(&input_text) {
        bail!(
            "Input text is too long ({} characters). Maximum allowed is {MAX_CHARS} characters.\nUse without --strict-length to enable automatic splitting.",
            input_text.chars().count()
        );
    }
    let chunks = split_text(&input_text);
    if chunks.is_empty() {
        bail!("Nothing to say: the input text has no readable characters");
    }

    let voice = config.resolve_voice(&cli.overrides())?;
    voice.params.validate()?;
    if cli.verbose {
        if voice.emotion.is_empty() {
            eprintln!("Voice: {}", voice.narrator);
        } else {
            eprintln!("Voice: {} ({})", voice.narrator, voice.emotion);
        }
        if !voice.params.describe().is_empty() {
            eprintln!("Params: {}", voice.params.describe());
        }
        eprintln!("Chunks: {}", chunks.len());
    }

    let playing = cli.out.is_none();
    if playing {
        check_mpv_available()?;
    }
    let queue = Queue::new()?;
    let use_queue = playing && cli.queue;

    if cli.bg {
        if fork_into_background(use_queue.then_some(&queue))? == ForkResult::Parent {
            return Ok(());
        }
        if use_queue && !queue.is_enqueued(std::process::id())? {
            // The parent failed to register us; take a ticket ourselves.
            queue.enqueue(std::process::id())?;
        }
    } else if use_queue {
        queue.enqueue(std::process::id())?;
    }

    let started = Instant::now();
    match &cli.out {
        Some(out) => save(&voice, &chunks, out, cli.verbose),
        None => play(
            &voice,
            &chunks,
            &queue,
            use_queue,
            cli.verbose,
            cli.verbose.then_some(started),
        ),
    }
}

fn read_input(cli: &Cli) -> Result<String> {
    if let Some(text) = &cli.text {
        Ok(text.clone())
    } else if let Some(file_path) = &cli.file {
        std::fs::read_to_string(file_path)
            .with_context(|| format!("Failed to read {}", file_path.display()))
    } else if !io::stdin().is_terminal() {
        // Read from stdin if available (pipe input)
        let mut buffer = String::new();
        io::stdin().read_to_string(&mut buffer)?;
        Ok(buffer.trim().to_string())
    } else {
        bail!("Either text argument, --text file, or pipe input must be specified")
    }
}

/// Synthesizes every chunk, passing the samples to `sink` as VOICEPEAK writes them, with the
/// volume applied and a short silence between chunks.
fn synthesize_all(
    voice: &Voice,
    chunks: &[String],
    verbose: bool,
    sink: &mut dyn FnMut(PcmFormat, Vec<u8>) -> Result<()>,
) -> Result<()> {
    let volume = voice.params.volume.unwrap_or(1.0);
    let mut format = None;
    for (i, chunk) in chunks.iter().enumerate() {
        if i > 0
            && let Some(format) = format
        {
            sink(format, format.silence(CHUNK_GAP_SECONDS))?;
        }
        voice.synthesize(chunk, verbose, &mut |piece_format, pcm| {
            if *format.get_or_insert(piece_format) != piece_format {
                bail!("Synthesized audio formats differ between chunks");
            }
            if piece_format.bits_per_sample != 16 {
                bail!(
                    "Unsupported sample size: {} bits",
                    piece_format.bits_per_sample
                );
            }
            let mut pcm = pcm.to_vec();
            wav::scale_volume(&mut pcm, volume);
            sink(piece_format, pcm)
        })?;
    }
    Ok(())
}

fn save(voice: &Voice, chunks: &[String], out: &Path, verbose: bool) -> Result<()> {
    let mut format = None;
    let mut pcm = Vec::new();
    synthesize_all(voice, chunks, verbose, &mut |piece_format, piece| {
        format.get_or_insert(piece_format);
        pcm.extend_from_slice(&piece);
        Ok(())
    })?;
    let format = format.context("No audio was synthesized")?;
    std::fs::write(out, wav::encode(format, &pcm)?)
        .with_context(|| format!("Failed to write {}", out.display()))?;
    println!("Audio saved to: {}", out.display());
    Ok(())
}

/// Synthesizes on a worker thread and streams the samples to mpv as soon as VOICEPEAK writes
/// them, so playback starts while the first chunk is still being synthesized.
fn play(
    voice: &Voice,
    chunks: &[String],
    queue: &Queue,
    use_queue: bool,
    verbose: bool,
    timer: Option<Instant>,
) -> Result<()> {
    thread::scope(|scope| {
        // Owned by this closure so that the worker stops early if playback fails.
        let (tx, rx) = mpsc::channel();
        scope.spawn(move || {
            let result = synthesize_all(voice, chunks, verbose, &mut |format, pcm| {
                tx.send(Ok((format, pcm)))
                    .map_err(|_| anyhow::anyhow!("Playback stopped"))
            });
            if let Err(e) = result {
                // Fails only if playback has already stopped, in which case nobody needs it.
                let _ = tx.send(Err(e));
            }
        });

        let (format, first) = rx.recv().context("Synthesis stopped unexpectedly")??;
        let pid = std::process::id();
        let lease = if use_queue {
            queue.wait_turn(pid)?
        } else {
            queue.start_playing(pid)?
        };
        let mut player = Player::spawn(format)?;
        lease.set_player(player.pid())?;
        if let Some(started) = timer {
            eprintln!(
                "Playback started in {:.0} ms",
                started.elapsed().as_secs_f64() * 1000.0
            );
        }

        player.write(&first)?;
        for result in rx {
            let (chunk_format, pcm) = result?;
            if chunk_format != format {
                bail!("Synthesized audio formats differ between chunks");
            }
            player.write(&pcm)?;
        }
        player.finish()?;
        drop(lease);
        Ok(())
    })
}

#[derive(Debug, PartialEq)]
#[cfg_attr(not(unix), allow(dead_code))]
enum ForkResult {
    Parent,
    Child,
}

/// Detaches into a background process. With `queue`, the parent takes the ticket on behalf of the
/// child before returning, so the order of invocation is kept even for back-to-back calls.
#[cfg(unix)]
fn fork_into_background(queue: Option<&Queue>) -> Result<ForkResult> {
    let mut fds = [0; 2];
    if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
        bail!("Failed to create pipe for background process");
    }
    let [read_fd, write_fd] = fds;

    unsafe {
        match libc::fork() {
            -1 => bail!("Failed to fork background process"),
            0 => {
                // Child: wait until the parent has registered our ticket (or exited), then detach
                libc::close(write_fd);
                let mut buf = [0u8; 1];
                libc::read(read_fd, buf.as_mut_ptr().cast(), 1);
                libc::close(read_fd);

                libc::setsid();
                let devnull = libc::open(c"/dev/null".as_ptr(), libc::O_RDWR);
                if devnull >= 0 {
                    libc::dup2(devnull, libc::STDOUT_FILENO);
                    libc::dup2(devnull, libc::STDERR_FILENO);
                    libc::close(devnull);
                }
                Ok(ForkResult::Child)
            }
            child => {
                libc::close(read_fd);
                let result = match queue {
                    Some(queue) => queue.enqueue(child as u32),
                    None => Ok(()),
                };
                libc::write(write_fd, [1u8].as_ptr().cast(), 1);
                libc::close(write_fd);
                result.map(|()| ForkResult::Parent)
            }
        }
    }
}

#[cfg(not(unix))]
fn fork_into_background(_queue: Option<&Queue>) -> Result<ForkResult> {
    bail!("--bg flag is only supported on Unix systems")
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory as _;

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn rejects_non_integer_speed() {
        assert!(Cli::try_parse_from(["vpsay", "--speed", "1.5", "text"]).is_err());
        let cli = Cli::try_parse_from(["vpsay", "--pitch", "-100", "text"]).unwrap();
        assert_eq!(cli.pitch, Some(-100));
    }

    #[test]
    fn preset_combines_with_narrator_and_emotion() {
        let cli =
            Cli::try_parse_from(["vpsay", "-p", "a", "-n", "b", "-e", "c=1", "text"]).unwrap();
        let overrides = cli.overrides();
        assert_eq!(overrides.preset.as_deref(), Some("a"));
        assert_eq!(overrides.narrator.as_deref(), Some("b"));
        assert_eq!(overrides.emotion.as_deref(), Some("c=1"));
    }
}
