//! Local file-path & byte-slice audio decoding via `symphonia` with load-time resampling.

use std::fmt;
use std::fs::File;
use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CODEC_TYPE_NULL, DecoderOptions};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use crate::pcm::{AudioBuffer, prepare_seamless_hold_loop, resample_stereo_interleaved};

/// Errors returned by audio decoding and backend operations.
#[derive(Debug)]
pub enum AudioError {
    Io(std::io::Error),
    Decode(String),
    NoAudioTrack,
    UnsupportedFormat(String),
    Backend(String),
}

impl fmt::Display for AudioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "audio I/O error: {err}"),
            Self::Decode(msg) => write!(f, "audio decode error: {msg}"),
            Self::NoAudioTrack => write!(f, "no decodable audio track found"),
            Self::UnsupportedFormat(msg) => write!(f, "unsupported audio format: {msg}"),
            Self::Backend(msg) => write!(f, "audio backend error: {msg}"),
        }
    }
}

impl std::error::Error for AudioError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<std::io::Error> for AudioError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

/// Decodes a local audio file (MP3 / OGG / WAV / FLAC / AAC / M4A) directly from disk
/// and resamples it to `target_sample_rate` as interleaved stereo `f32` PCM.
pub fn decode_audio_file(
    path: &Path,
    target_sample_rate: u32,
) -> Result<Arc<AudioBuffer>, AudioError> {
    let file = File::open(path)?;
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    decode_media_source(Box::new(file), hint, target_sample_rate, false)
}

/// Decodes audio bytes in memory and resamples to `target_sample_rate` as interleaved stereo `f32`.
pub fn decode_audio_bytes(
    bytes: Vec<u8>,
    hint_ext: Option<&str>,
    target_sample_rate: u32,
) -> Result<Arc<AudioBuffer>, AudioError> {
    let mut hint = Hint::new();
    if let Some(ext) = hint_ext {
        hint.with_extension(ext);
    }
    decode_media_source(Box::new(Cursor::new(bytes)), hint, target_sample_rate, false)
}

/// Decodes a loopable slide-hold sample with gapless codec trimming, resamples to
/// `target_sample_rate`, and prepares a click-free, gap-free seamless loop buffer.
pub fn decode_slide_hold_loop_file(
    path: &Path,
    target_sample_rate: u32,
) -> Result<Arc<AudioBuffer>, AudioError> {
    let file = File::open(path)?;
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let decoded = decode_media_source(Box::new(file), hint, target_sample_rate, true)?;
    Ok(prepare_seamless_hold_loop(decoded))
}

fn decode_media_source(
    source: Box<dyn MediaSource>,
    hint: Hint,
    target_sample_rate: u32,
    enable_gapless: bool,
) -> Result<Arc<AudioBuffer>, AudioError> {
    let mss = MediaSourceStream::new(source, Default::default());
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions {
                enable_gapless,
                ..FormatOptions::default()
            },
            &MetadataOptions::default(),
        )
        .map_err(|err| AudioError::Decode(err.to_string()))?;

    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or(AudioError::NoAudioTrack)?;

    let track_id = track.id;
    let codec_params = track.codec_params.clone();
    let mut decoder = symphonia::default::get_codecs()
        .make(&codec_params, &DecoderOptions::default())
        .map_err(|err| AudioError::UnsupportedFormat(err.to_string()))?;

    let mut src_sample_rate = codec_params.sample_rate;
    let mut stereo_pcm: Vec<f32> = Vec::new();
    let mut sample_buf: Option<SampleBuffer<f32>> = None;

    loop {
        let packet = match format.next_packet() {
            Ok(packet) => packet,
            Err(SymphoniaError::IoError(err))
                if err.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(err) => return Err(AudioError::Decode(err.to_string())),
        };

        if packet.track_id() != track_id {
            continue;
        }

        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(SymphoniaError::IoError(err))
                if err.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(err) => return Err(AudioError::Decode(err.to_string())),
        };

        let spec = *decoded.spec();
        let channels = spec.channels.count();
        if channels == 0 {
            continue;
        }
        src_sample_rate.get_or_insert(spec.rate);

        let capacity = decoded.capacity() as u64;
        let sbuf = match sample_buf.as_mut() {
            Some(buf) if buf.capacity() >= (capacity as usize) * channels => buf,
            _ => {
                sample_buf = Some(SampleBuffer::<f32>::new(capacity, spec));
                sample_buf.as_mut().expect("sample buffer just initialized")
            }
        };
        sbuf.copy_interleaved_ref(decoded);
        let interleaved = sbuf.samples();

        match channels {
            1 => {
                stereo_pcm.reserve(interleaved.len() * 2);
                for &s in interleaved {
                    stereo_pcm.push(s);
                    stereo_pcm.push(s);
                }
            }
            2 => {
                stereo_pcm.extend_from_slice(interleaved);
            }
            n => {
                let frames = interleaved.len() / n;
                stereo_pcm.reserve(frames * 2);
                for frame in interleaved.chunks_exact(n) {
                    // Fold multi-channel audio cleanly into stereo (L/R + center/surround energy).
                    let mut l = frame[0];
                    let mut r = frame[1];
                    if n >= 3 {
                        let center = frame[2] * 0.707_106_77;
                        l += center;
                        r += center;
                    }
                    let extra = &frame[3.min(n)..];
                    if !extra.is_empty() {
                        let scale = 0.5 / (extra.len() as f32).sqrt();
                        for (idx, &s) in extra.iter().enumerate() {
                            if idx % 2 == 0 {
                                l += s * scale;
                            } else {
                                r += s * scale;
                            }
                        }
                    }
                    stereo_pcm.push(l);
                    stereo_pcm.push(r);
                }
            }
        }
    }

    let src_rate = src_sample_rate
        .ok_or_else(|| AudioError::Decode("audio stream did not report a sample rate".into()))?;
    let out_rate = if target_sample_rate == 0 {
        src_rate
    } else {
        target_sample_rate
    };

    let final_pcm = if src_rate == out_rate {
        stereo_pcm
    } else {
        resample_stereo_interleaved(&stereo_pcm, src_rate, out_rate)
    };

    Ok(Arc::new(AudioBuffer::from_stereo_interleaved(
        final_pcm, out_rate,
    )))
}
