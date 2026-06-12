use std::io::{Cursor, ErrorKind};

use symphonia::core::audio::{SampleBuffer, Signal};
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::default::{get_codecs, get_probe};
use thiserror::Error;

#[derive(Debug, Clone)]
pub struct AudioBuffer {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
    pub duration_seconds: f32,
}

#[derive(Debug, Error)]
pub enum AudioError {
    #[error("the uploaded file could not be probed as supported audio")]
    UnsupportedFormat,
    #[error("the uploaded audio has no default track")]
    MissingDefaultTrack,
    #[error("the uploaded audio track has no sample rate")]
    MissingSampleRate,
    #[error("audio decoding failed: {0}")]
    Decode(String),
}

pub fn decode_audio_bytes(
    bytes: Vec<u8>,
    filename: Option<&str>,
) -> Result<AudioBuffer, AudioError> {
    let cursor = Cursor::new(bytes);
    let media_source =
        MediaSourceStream::new(Box::new(cursor), MediaSourceStreamOptions::default());
    let mut hint = Hint::new();

    if let Some(extension) = filename.and_then(extension_from_filename) {
        hint.with_extension(extension);
    }

    let probed = get_probe()
        .format(
            &hint,
            media_source,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|_| AudioError::UnsupportedFormat)?;

    let mut format = probed.format;
    let track = format
        .default_track()
        .ok_or(AudioError::MissingDefaultTrack)?;
    let track_id = track.id;
    let sample_rate = track
        .codec_params
        .sample_rate
        .ok_or(AudioError::MissingSampleRate)?;

    let mut decoder = get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|err| AudioError::Decode(err.to_string()))?;

    let mut mono_samples = Vec::new();

    loop {
        let packet = match format.next_packet() {
            Ok(packet) => packet,
            Err(SymphoniaError::IoError(error)) if error.kind() == ErrorKind::UnexpectedEof => {
                break;
            }
            Err(SymphoniaError::ResetRequired) => {
                return Err(AudioError::Decode(
                    "decoder reset required while reading the stream".to_string(),
                ));
            }
            Err(err) => return Err(AudioError::Decode(err.to_string())),
        };

        if packet.track_id() != track_id {
            continue;
        }

        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(err) => return Err(AudioError::Decode(err.to_string())),
        };

        let spec = *decoded.spec();
        let channels = spec.channels.count();
        if channels == 0 {
            continue;
        }

        let mut sample_buffer = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        sample_buffer.copy_interleaved_ref(decoded);
        append_mono_samples(sample_buffer.samples(), channels, &mut mono_samples);
    }

    if mono_samples.is_empty() {
        return Err(AudioError::Decode(
            "audio stream did not produce any samples".to_string(),
        ));
    }

    let duration_seconds = mono_samples.len() as f32 / sample_rate as f32;

    Ok(AudioBuffer {
        samples: mono_samples,
        sample_rate,
        duration_seconds,
    })
}

fn extension_from_filename(filename: &str) -> Option<&str> {
    filename
        .rsplit_once('.')
        .map(|(_, extension)| extension)
        .filter(|extension| !extension.is_empty())
}

fn append_mono_samples(interleaved: &[f32], channels: usize, output: &mut Vec<f32>) {
    if channels == 1 {
        output.extend_from_slice(interleaved);
        return;
    }

    for frame in interleaved.chunks_exact(channels) {
        output.push(frame.iter().sum::<f32>() / channels as f32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_extensions_from_filenames() {
        assert_eq!(extension_from_filename("melody.mp3"), Some("mp3"));
        assert_eq!(extension_from_filename("melody"), None);
    }

    #[test]
    fn folds_interleaved_stereo_to_mono() {
        let mut samples = Vec::new();

        append_mono_samples(&[1.0, -1.0, 0.5, 0.25], 2, &mut samples);

        assert_eq!(samples, vec![0.0, 0.375]);
    }
}
