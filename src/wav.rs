use anyhow::{Result, bail};

/// Format of the PCM data inside a WAV file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PcmFormat {
    pub channels: u16,
    pub sample_rate: u32,
    pub bits_per_sample: u16,
}

impl PcmFormat {
    /// Bytes per sample frame (all channels).
    pub fn block_align(&self) -> usize {
        usize::from(self.channels) * usize::from(self.bits_per_sample / 8)
    }

    /// Zero samples lasting `seconds`.
    pub fn silence(&self, seconds: f32) -> Vec<u8> {
        let frames = (self.sample_rate as f32 * seconds).round() as usize;
        vec![0; frames * self.block_align()]
    }
}

/// Location of the sample data inside a WAV file image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DataChunk {
    pub format: PcmFormat,
    /// Offset of the first sample byte.
    pub offset: usize,
    /// Size recorded in the chunk header. VOICEPEAK writes 0 here until the file is finished.
    pub declared_size: usize,
}

/// Scans the RIFF chunks up to the `data` chunk header. Returns `None` if `wav` ends before it,
/// which happens while VOICEPEAK is still writing the file.
pub fn scan(wav: &[u8]) -> Result<Option<DataChunk>> {
    if wav.len() < 12 {
        return Ok(None);
    }
    if &wav[0..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        bail!("Not a WAV file");
    }

    let mut format = None;
    let mut offset = 12;
    while offset + 8 <= wav.len() {
        let id = &wav[offset..offset + 4];
        let size = u32::from_le_bytes(wav[offset + 4..offset + 8].try_into()?) as usize;
        let body_start = offset + 8;

        match id {
            b"fmt " => {
                if wav.len() < body_start + 16 {
                    return Ok(None);
                }
                let body = &wav[body_start..body_start + 16];
                let audio_format = u16::from_le_bytes([body[0], body[1]]);
                if audio_format != 1 {
                    bail!("Unsupported WAV encoding (format tag {audio_format})");
                }
                format = Some(PcmFormat {
                    channels: u16::from_le_bytes([body[2], body[3]]),
                    sample_rate: u32::from_le_bytes(body[4..8].try_into()?),
                    bits_per_sample: u16::from_le_bytes([body[14], body[15]]),
                });
            }
            b"data" => {
                let Some(format) = format else {
                    bail!("WAV data chunk appears before fmt chunk");
                };
                return Ok(Some(DataChunk {
                    format,
                    offset: body_start,
                    declared_size: size,
                }));
            }
            _ => {}
        }

        // Chunks are padded to an even size.
        offset = body_start + size + (size & 1);
    }
    Ok(None)
}

/// Whether the headers of a WAV file image of `len` bytes have been finalized: the RIFF size and
/// a non-zero data size both match the file length. VOICEPEAK writes a data size of 0 first and
/// rewrites the sizes only after all samples are written, so this tells a finished file from one
/// that is still growing (a header-only file also has a matching RIFF size).
pub fn is_finished(header: &[u8], len: usize) -> Result<bool> {
    let Some(data) = scan(header)? else {
        return Ok(false);
    };
    let riff_size = u32::from_le_bytes(header[4..8].try_into()?) as usize;
    let data_end = data.offset + data.declared_size;
    Ok(data.declared_size > 0 && riff_size + 8 == len && (data_end == len || data_end + 1 == len))
}

/// Splits a PCM WAV file image into its format and raw sample data.
pub fn parse(wav: &[u8]) -> Result<(PcmFormat, &[u8])> {
    let Some(data) = scan(wav)? else {
        bail!("WAV file has no data chunk");
    };
    let end = data
        .offset
        .saturating_add(data.declared_size)
        .min(wav.len());
    Ok((data.format, &wav[data.offset..end]))
}

/// Builds a WAV file image from 16-bit PCM samples.
pub fn encode(format: PcmFormat, pcm: &[u8]) -> Result<Vec<u8>> {
    if format.bits_per_sample != 16 || !(1..=2).contains(&format.channels) {
        bail!("Only 16-bit mono/stereo PCM is supported: {format:?}");
    }
    let data_size = u32::try_from(pcm.len())?;
    let byte_rate = format.sample_rate * format.block_align() as u32;

    let mut wav = Vec::with_capacity(44 + pcm.len() + 1);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_size + (data_size & 1)).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&format.channels.to_le_bytes());
    wav.extend_from_slice(&format.sample_rate.to_le_bytes());
    wav.extend_from_slice(&byte_rate.to_le_bytes());
    wav.extend_from_slice(&(format.block_align() as u16).to_le_bytes());
    wav.extend_from_slice(&format.bits_per_sample.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_size.to_le_bytes());
    wav.extend_from_slice(pcm);
    if data_size & 1 == 1 {
        wav.push(0);
    }
    Ok(wav)
}

/// Multiplies 16-bit samples by `volume`, clipping at the sample range.
pub fn scale_volume(pcm: &mut [u8], volume: f32) {
    if volume == 1.0 {
        return;
    }
    for sample in pcm.as_chunks_mut::<2>().0 {
        let value = f32::from(i16::from_le_bytes(*sample)) * volume;
        let scaled = value
            .round()
            .clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16;
        sample.copy_from_slice(&scaled.to_le_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONO_48K: PcmFormat = PcmFormat {
        channels: 1,
        sample_rate: 48000,
        bits_per_sample: 16,
    };

    /// The header VOICEPEAK writes before any samples: a JUNK chunk, fmt, and a data chunk of size 0.
    fn voicepeak_header() -> Vec<u8> {
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&96u32.to_le_bytes());
        wav.extend_from_slice(b"WAVEJUNK");
        wav.extend_from_slice(&52u32.to_le_bytes());
        wav.extend_from_slice(&[0; 52]);
        let fmt = encode(MONO_48K, &[]).unwrap();
        wav.extend_from_slice(&fmt[12..36]);
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&0u32.to_le_bytes());
        wav
    }

    #[test]
    fn roundtrip() {
        let pcm: Vec<u8> = (0..200u8).collect();
        let wav = encode(MONO_48K, &pcm).unwrap();
        let (format, data) = parse(&wav).unwrap();
        assert_eq!(format, MONO_48K);
        assert_eq!(data, pcm.as_slice());
        assert!(is_finished(&wav, wav.len()).unwrap());
    }

    #[test]
    fn skips_unknown_chunks() {
        let pcm = [1u8, 2, 3, 4];
        let wav = encode(MONO_48K, &pcm).unwrap();
        // Insert an odd-sized LIST chunk (with padding byte) between fmt and data.
        let data_pos = wav.windows(4).position(|w| w == b"data").unwrap();
        let mut patched = wav[..data_pos].to_vec();
        patched.extend_from_slice(b"LIST\x03\x00\x00\x00abc\x00");
        patched.extend_from_slice(&wav[data_pos..]);
        let (_, data) = parse(&patched).unwrap();
        assert_eq!(data, pcm);
    }

    #[test]
    fn rejects_non_wav() {
        assert!(parse(b"not a wav file").is_err());
    }

    #[test]
    fn growing_voicepeak_file_is_not_finished_until_headers_are_rewritten() {
        let header = voicepeak_header();
        // Header not complete yet.
        assert_eq!(scan(&header[..50]).unwrap(), None);

        let chunk = scan(&header).unwrap().unwrap();
        assert_eq!(chunk.format, MONO_48K);
        assert_eq!(chunk.offset, 104);
        // Its RIFF size already matches the length, but there are no samples yet.
        assert!(!is_finished(&header, header.len()).unwrap());

        let mut wav = header.clone();
        wav.extend_from_slice(&[7; 1000]);
        assert!(!is_finished(&wav, wav.len()).unwrap());

        // VOICEPEAK finally rewrites the RIFF and data sizes.
        let riff_size = (wav.len() - 8) as u32;
        wav[4..8].copy_from_slice(&riff_size.to_le_bytes());
        wav[100..104].copy_from_slice(&1000u32.to_le_bytes());
        assert!(is_finished(&wav, wav.len()).unwrap());
        assert_eq!(parse(&wav).unwrap().1, &[7; 1000]);
    }

    #[test]
    fn scales_and_clips_volume() {
        let mut pcm = Vec::new();
        for sample in [1000i16, -1000, 30000, -30000] {
            pcm.extend_from_slice(&sample.to_le_bytes());
        }
        scale_volume(&mut pcm, 2.0);
        let samples: Vec<i16> = pcm
            .as_chunks::<2>()
            .0
            .iter()
            .map(|s| i16::from_le_bytes(*s))
            .collect();
        assert_eq!(samples, [2000, -2000, i16::MAX, i16::MIN]);
    }

    #[test]
    fn silence_length_follows_format() {
        assert_eq!(MONO_48K.silence(0.3).len(), 14400 * 2);
    }
}
