# voicepeak-cli

**[日本語](README_ja.md) | English**

A command-line interface wrapper for VOICEPEAK text-to-speech software with preset management and automatic audio playback.

## What's Different from the Original VOICEPEAK Command?

This wrapper enhances the original VOICEPEAK CLI with several powerful features:

- 🎵 **Auto-play with mpv** - Automatically plays generated audio when no output file is specified
- 📝 **Voice presets** - Save and reuse combinations of narrator, emotions, and pitch settings
- ⚡ **Fast start** - Playback starts ~0.6–0.8 s after invocation: the audio is streamed to mpv while VOICEPEAK is still writing it
- 📜 **Long text support** - Splits texts longer than 140 characters at sentence boundaries and plays them seamlessly
- 🧾 **Ordered playback** - `--queue` waits for other playback and plays in the order of invocation
- 🛡️ **Robust against VOICEPEAK failures** - Retries VOICEPEAK's random crashes and detects when it hangs after writing the audio
- 🔄 **Pipe input support** - Accept text from stdin: `echo "text" | vpsay`
- 🚀 **Background execution** - Run with `--bg` to return shell control immediately while audio generates and plays
- 🔇 **Clean output** - Suppresses technical output by default (use `--verbose` to see debug info)
- ⚙️ **Configuration file** - Store your preferred settings in `~/.config/vpsay/config.toml`

## Key Benefits

- **Enhanced Workflow**: No need to manually save and play audio files - just run and listen
- **Batch Processing**: Handle long documents without worrying about character limits  
- **Flexible Input**: Works with direct text, files, or piped input from other commands
- **Personalization**: Save your favorite voice configurations for consistent results
- **Professional Output**: Clean interface with optional verbose mode for debugging

## Requirements

- macOS
- [VOICEPEAK](https://www.ai-j.jp/voicepeak/) installed at `/Applications/voicepeak.app/`
- [mpv](https://mpv.io/) for audio playback (install via Homebrew: `brew install mpv`)
- For building: Rust 1.89+

## Installation

### From crates.io (Recommended)

```bash
cargo install voicepeak-cli
```

### From source

1. Clone this repository
2. Build and install:
   ```bash
   cargo install --path .
   ```

## Usage

### Basic Usage

```bash
# Simple text-to-speech (requires preset or --narrator)
vpsay "こんにちは、世界！"

# With explicit narrator
vpsay "こんにちは、世界！" --narrator "Natsuki Karin"

# Save to file instead of auto-play
vpsay "こんにちは、世界！" --narrator "Natsuki Karin" -o output.wav

# Read from file
vpsay -t input.txt --narrator "Natsuki Karin"

# Pipe input
echo "こんにちは、世界！" | vpsay --narrator "Natsuki Karin"
cat document.txt | vpsay -p karin-happy
```

### Using Presets

```bash
# List available presets
vpsay --list-presets

# Use a preset
vpsay "こんにちは、世界！" -p karin-happy

# Override preset settings (each option replaces only that setting)
vpsay "こんにちは、世界！" -p karin-happy --emotion "sasayaki=50"
```

### Voice Controls

```bash
# Control speech parameters
vpsay "こんにちは、世界！" --narrator "Natsuki Karin" --speed 120 --pitch 50

# Change the volume (applied by vpsay; 1.0 is unchanged)
vpsay "こんにちは、世界！" --volume 0.5

# List available narrators
vpsay --list-narrator

# List emotions for a specific narrator
vpsay --list-emotion "Natsuki Karin"
```

### Text Length Handling

```bash
# Allow automatic text splitting (default)
vpsay "very long text..."

# Strict mode: reject texts longer than 140 characters
vpsay "text" --strict-length
```

VOICEPEAK accepts at most 140 characters at a time. Longer text is split into chunks of whole sentences (a sentence longer than 140 characters is split at a comma or space), and a 0.3-second pause is inserted between chunks. A line break ends a sentence: a line without closing punctuation is read with "。" appended, since VOICEPEAK ignores line breaks.

### Background Execution

```bash
# Run in background (returns shell control immediately)
vpsay --bg "こんにちは、世界！"

# Combine with other options
vpsay --bg -p karin-happy "こんにちは、世界！"
vpsay --bg -o output.wav "こんにちは、世界！"
echo "こんにちは" | vpsay --bg

# Play in the order of invocation without overlapping
vpsay --bg --queue "ビルドを開始するわよ"
vpsay --bg --queue "ビルドが完了したわよ"
```

### Playback Queue

| Invocation | Behavior |
|---|---|
| without `--queue` (default) | Plays immediately. May overlap with other playback. |
| with `--queue` | Synthesizes immediately, but starts playing only after all other playback (with or without `--queue`) has finished. Queued invocations play in the order they were started. |

`--queue` has no effect with `-o`. VOICEPEAK cannot run twice at the same time, so synthesis itself still waits for other invocations' synthesis.

## Configuration

Configuration is stored in `~/.config/vpsay/config.toml`. The file is automatically created on first run.

> **Upgrading from v0.8.x or earlier:** The command was renamed from `vp` to `vpsay` in v0.9.0 to avoid conflicting with Vite+ (`vp`). Move your old `~/.config/vp/config.toml` to `~/.config/vpsay/config.toml`.

### Example Configuration

```toml
default_preset = "karin-custom"

[[presets]]
name = "karin-custom"
narrator = "Natsuki Karin"
emotions = [
    { name = "hightension", value = 10 },
    { name = "sasayaki", value = 20 },
]
pitch = 30
speed = 120

[[presets]]
name = "karin-normal"
narrator = "Natsuki Karin"

[[presets]]
name = "karin-happy"
narrator = "Natsuki Karin"
emotions = [{ name = "hightension", value = 50 }]
volume = 0.8
```

### Configuration Fields

- `default_preset`: Optional. Preset to use when no `-p` option is specified
- `presets`: Array of voice presets

#### Preset Fields

- `name`: Unique preset identifier
- `narrator`: Voice narrator name. Use the name shown by `vpsay --list-narrator` (e.g. `Natsuki Karin`). Japanese names such as `夏色花梨` crash VOICEPEAK 1.2.23
- `emotions`: Optional. Array of emotion parameters with `name` and `value` (see `vpsay --list-emotion <NARRATOR>`)
- `speed` / `pitch` / `volume`: Optional. Same meaning as the command-line options

## Command-Line Options

```
Usage: vpsay [OPTIONS] [TEXT]

Arguments:
  [TEXT]  Text to say (or pipe from stdin)

Options:
  -t, --text <FILE>              Text file to say
  -o, --out <FILE>               Path of output WAV file (optional - will play with mpv if not specified)
  -n, --narrator <NAME>          Name of voice (use --list-narrator to see available voices)
  -e, --emotion <EXPR>           Emotion expression (e.g., happy=50,sad=50)
  -p, --preset <NAME>            Use voice preset (use --list-presets to see available presets)
      --speed <VALUE>            Speed (50 - 200)
      --pitch <VALUE>            Pitch (-300 - 300)
      --volume <VALUE>           Volume scale (default 1.0)
      --list-narrator            Print voice list
      --list-emotion <NARRATOR>  Print emotion list for given voice
      --list-presets             Print available presets
      --strict-length            Reject input longer than 140 characters instead of splitting it
      --queue                    Wait until other playback finishes, playing in the order of invocation
      --bg                       Run in background (return immediately)
  -v, --verbose                  Enable verbose output (show VOICEPEAK messages and timings)
  -h, --help                     Print help
  -V, --version                  Print version
```

## Parameter Priority

When multiple sources specify the same parameter, the priority order is:

1. Command-line options (highest priority)
2. The preset (`-p`, or `default_preset` when `-p` is omitted)
3. VOICEPEAK's defaults (lowest priority)

Each setting is overridden on its own. For example, `vpsay "text" -p karin-happy -e "sasayaki=50"` keeps the preset's narrator, speed, pitch and volume and only replaces the emotions. `-e` replaces the preset's emotions as a whole.

## License

This project is licensed under the MIT License - see the [LICENSE](LICENSE) file for details.
The use of VOICEPEAK and the audio it generates is subject to VOICEPEAK's license agreement.

## Contributing

Contributions are welcome! Please see [CONTRIBUTING.md](CONTRIBUTING.md) for detailed guidelines on how to contribute to this project.
