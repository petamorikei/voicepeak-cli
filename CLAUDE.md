# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project Overview

This is a Rust CLI application called `voicepeak-cli` that serves as a wrapper for the VOICEPEAK text-to-speech software. Current version: v0.10.0

It provides enhanced functionality including:

- Voice presets combining narrator and emotion settings
- Automatic audio playback with mpv when no output file is specified, streamed while VOICEPEAK is still writing the audio
- `--queue`: ordered, non-overlapping playback across processes
- File locking so that VOICEPEAK never runs twice at the same time
- Background execution with `--bg` flag (fork + setsid)
- All original VOICEPEAK CLI options are supported

The application wraps `/Applications/voicepeak.app/Contents/MacOS/voicepeak` and requires mpv for audio playback.
It is the VOICEPEAK counterpart of `voicevox-cli` (`vvsay`); keep their behavior aligned where the engines allow.

## Development Commands

### Build and Run
- `cargo build` - Build the project
- `cargo run` - Build and run the application
- `cargo check` - Check for compilation errors without building

### Testing and Quality
- `cargo test` - Run tests
- `cargo clippy --all-targets` - Run the Rust linter
- `cargo fmt` - Format code according to Rust standards
- CI also builds on Windows: keep Unix-only code (`libc`, fork) behind `#[cfg(unix)]`

### Release
- `cargo build --release` - Build optimized release version

## Architecture

Library + binary crate (edition 2024, Rust 1.89+), no `mod.rs`:

- `src/lib.rs` - Library crate entry point
- `src/main.rs` - Binary crate entry point, calls `cli::run`
- `src/cli.rs` - clap definition and the main flow (input → voice resolution → validation → optional fork → synthesis → play/save)
- `src/config.rs` - `~/.config/vpsay/config.toml`, presets, voice resolution
- `src/voicepeak.rs` - Running VOICEPEAK: lock, retries, streaming its output file, hang detection, listing commands, `VoiceParams` validation
- `src/text_splitter.rs` - Splitting text into chunks of whole sentences of at most 140 characters
- `src/wav.rs` - WAV parsing/encoding, header-finalization check, volume scaling
- `src/player.rs` - mpv fed with raw PCM through stdin, so audio can be appended while playing
- `src/queue.rs` - `--queue` ticket queue shared between processes (JSON state + file lock in `~/.local/state/vpsay`)
- `Cargo.toml` - Dependencies: anyhow, clap, tempfile, serde, serde_json, toml, dirs, libc (Unix only)

## Things to keep in mind

- **VOICEPEAK 1.2.x failure modes** (measured with 1.2.23/1.2.24; about 5% of runs each):
  - Random SIGSEGV ~0.3 s after launch, before writing anything: retried (10 attempts, backoff 0.5 s → 5 s).
  - Never exiting after the output file is complete: once the WAV headers are finalized, VOICEPEAK gets 0.5 s to exit and is then killed; the file is used as is.
  - Deterministic errors are not retried: exit code 1 (bad option values such as `--speed 1.5`) and SIGABRT (unknown narrator, unknown emotion, Japanese narrator names).
  - `--list-emotion` with an unknown narrator prints `Invalid voice` and exits with code 1.
- **Streaming**: VOICEPEAK writes a header with data size 0 (a JUNK chunk, fmt, data at offset 96, samples from 104), appends samples while synthesizing (~9x real time), and rewrites the RIFF/data sizes last. `OutputReader` passes new whole frames on as they appear; the file is finished when both sizes match the file length. Samples are append-only and the output is identical for the same input, so a retry skips the samples already played.
- **Chunks**: whole sentences are packed up to 140 characters; a line break ends a sentence and gets "。" if it has no closing punctuation (VOICEPEAK ignores line breaks). Half-width `.`, `!` and `?` end a sentence only before whitespace or the end of the text, so that `0.5` or `v0.9.0` stays in one chunk (same rule as vvsay). 0.3 s of silence is inserted between chunks: separately synthesized chunks have shorter pauses than VOICEPEAK leaves between sentences within one call.
- **Queue entries are tied to both vpsay and its mpv**: mpv keeps playing buffered PCM after vpsay is killed, so an entry is pruned only when both PIDs are dead. The VOICEPEAK lock is held per chunk, never while waiting in the queue, so the two locks cannot deadlock.
- `--bg` forks after input, voice resolution and validation, so errors reach the caller.

## System Requirements

This application requires:
- macOS operating system
- VOICEPEAK installed at `/Applications/voicepeak.app/Contents/MacOS/voicepeak`
- mpv installed and available in PATH (`brew install mpv`) for playback

VOICEPEAK is checked only when it is needed (not for `--help` or `--list-presets`), and mpv only when playing.

This structure allows the functionality to be used both as a CLI application and as a library in other Rust projects.

## Configuration

The application uses `~/.config/vpsay/config.toml` for preset configuration:

```toml
default_preset = "karin-normal"

[[presets]]
name = "karin-normal"
narrator = "Natsuki Karin"

[[presets]]
name = "karin-happy"
narrator = "Natsuki Karin"
emotions = [{ name = "hightension", value = 50 }]
pitch = 30
speed = 120
volume = 0.8
```

- `default_preset`: Optional default preset name
- `presets`: Array of available voice presets; `emotions`, `speed`, `pitch` and `volume` are optional
- Precedence, as in vvsay: CLI > preset (`-p`, or `default_preset` without `-p`) > VOICEPEAK defaults, field by field. `-e` replaces the preset's emotions as a whole
- `narrator` must be the name shown by `--list-narrator` (e.g. `Natsuki Karin`); Japanese names such as `夏色花梨` crash VOICEPEAK 1.2.23

## Usage Examples

```bash
# Basic text-to-speech with auto-play (uses default preset if configured)
./target/debug/vpsay "Hello world"

# Use specific preset
./target/debug/vpsay "こんにちは" -p karin-happy

# Override individual parameters
./target/debug/vpsay "こんにちは" -p karin-happy -e "sasayaki=30"

# Save to file (no auto-play)
./target/debug/vpsay "Hello" -o output.wav

# List available presets (shows default)
./target/debug/vpsay --list-presets

# Long text with automatic splitting (default behavior)
./target/debug/vpsay "Very long text..." -p karin-normal

# Reject long text (strict mode)
./target/debug/vpsay "Very long text..." --strict-length -p karin-normal
# Error: Input text is too long (183 characters). Maximum allowed is 140 characters.

# Background execution (return shell control immediately)
./target/debug/vpsay --bg "Hello world" -p karin-normal

# Ordered, non-overlapping playback
./target/debug/vpsay --bg --queue "First"
./target/debug/vpsay --bg --queue "Second"
```