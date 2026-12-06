# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.10.0] - 2026-12-06

### Added
- `--queue`: waits until other playback finishes and plays in the order of invocation, like `vvsay --queue`
- `--volume`: volume scale applied by vpsay (VOICEPEAK has no volume option)
- Presets can set `volume`

### Changed
- **Breaking:** Removed `--playback-mode`. Playback now streams the audio to mpv while VOICEPEAK is still writing it, so it starts ~0.6–0.8 s after invocation regardless of the text length
- Long text is split into chunks of whole sentences (up to 140 characters), with a 0.3 s pause between chunks instead of 1 s. A line break ends a sentence; half-width `.`, `!` and `?` end a sentence only before whitespace or the end of the text, so `0.5` is no longer split
- `-p` can be combined with `-n` and `-e`: as with `default_preset`, each option overrides only that setting of the preset (the same precedence as vvsay)
- **Breaking:** `-e` no longer drops the pitch of `default_preset`; use `--pitch 0` to reset it
- `emotions` in presets, and `presets` itself, can be omitted
- **Breaking:** The config at the old `~/.config/vp/config.toml` is no longer copied automatically; move it to `~/.config/vpsay/config.toml`
- ffmpeg is no longer required: chunks are joined by vpsay
- When VOICEPEAK does not exit after writing the audio, the audio is used after 0.5 s instead of waiting for the 15 s timeout and synthesizing again
- Errors that would recur are no longer retried: invalid option values, and VOICEPEAK aborting on an unknown narrator or emotion
- `--speed`, `--pitch` and `--volume` are validated before synthesis, so `--bg` reports invalid values instead of failing silently
- `--list-emotion` with an unknown narrator is an error
- VOICEPEAK is checked only when needed and mpv only when playing, so `--help`, `--version` and `--list-presets` work without them
- Progress messages are no longer printed; `--verbose` prints the voice, parameters, chunk count and timings to stderr
- **Breaking (library):** Edition 2024 (Rust 1.89+), errors use `anyhow`, the CLI uses clap's derive API, and the library API was reorganized (`cli::run`, `voicepeak::Voice`, `player`, `queue`, `wav`); `audio`, `audio_merge`, `env_check`, the deprecated `presets` module and `config::get_presets_map` were removed, and `VoicePreset`'s `pitch` and `speed` moved into `params: VoiceParams`

## [0.9.0] - 2026-10-21

### Changed
- **Breaking:** Renamed the command from `vp` to `vpsay` to avoid conflicting with Vite+ (`vp`)
- Config moved from `~/.config/vp/config.toml` to `~/.config/vpsay/config.toml`; an existing config at the old path is copied automatically on first run
- Lock file moved to `vpsay/vpsay.lock` in the config directory

## [0.8.1] - 2026-10-18

### Fixed
- Playback cutting off at the beginning and end: mpv's coreaudio output failed with mono audio on some devices and fell back to avfoundation; audio is now upmixed to stereo
- Silence inserted between merged chunks now matches the input WAV format (VOICEPEAK outputs 48kHz), so it is exactly 1 second

### Changed
- Docs use the English narrator name `Natsuki Karin`; Japanese narrator names crash VOICEPEAK 1.2.23
- Retry wait now uses exponential backoff (0.5s, 1s, 2s, 4s, then 5s) instead of a fixed 5 seconds
- Removed `pkill -f voicepeak` before retries, which could kill unrelated processes such as the VOICEPEAK editor; timed-out processes are still killed by PID

## [0.8.0] - 2026-02-17

### Added
- `--bg` flag for background execution using fork() + setsid()
- Shell returns control immediately while audio generates and plays in the background
- All existing flags and options work with `--bg`
- stdout/stderr suppressed in background mode

### Changed
- Added `libc` dependency for process forking

## [0.7.0] - 2025-10-23

### Added
- File locking mechanism to prevent concurrent VOICEPEAK execution
- Exclusive lock using `~/.config/vp/vp.lock` ensures safe parallel command execution
- Multiple `vp` commands can now be run simultaneously without interference

### Fixed
- Parallel execution no longer causes process conflicts and failures
- Eliminates race conditions when multiple instances try to use VOICEPEAK

### Changed
- Added `fs2` dependency for file locking functionality

## [0.6.1] - 2025-08-12

### Changed
- Improved preset help to reference --list-presets

## [0.6.0] - 2025-08-12

### Added
- Robust retry logic (10 attempts with 5-second wait between attempts)
- 15-second timeout for VOICEPEAK command execution
- Automatic cleanup of hung VOICEPEAK processes before retry

## [0.5.0] - 2025-08-10

### Added
- Speed parameter support in presets and CLI
- Enhanced documentation for new options and stdin support
