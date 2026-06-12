use serde::Serialize;

use crate::audio::AudioBuffer;
use crate::kalimba::{map_frequency_to_tine, KalimbaTine, TINE_MAPPING};

const TARGET_SAMPLE_RATE: u32 = 11_025;
const FRAME_SIZE: usize = 2_048;
const HOP_SIZE: usize = 512;
const MIN_DETECT_FREQUENCY_HZ: f32 = 50.0;
const MAX_DETECT_FREQUENCY_HZ: f32 = 2_000.0;
const YIN_THRESHOLD: f32 = 0.15;
const MIN_RMS: f32 = 0.01;
const MIN_CONFIDENCE: f32 = 0.65;

#[derive(Debug, Clone, Serialize)]
pub struct DetectedNote {
    pub tine: u8,
    pub note: String,
    pub octave: i8,
    pub start_time_seconds: f32,
    pub duration_seconds: f32,
    pub frequency_hz: f32,
    pub confidence: f32,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProcessAudioResponse {
    pub notes: Vec<DetectedNote>,
    pub confidence: f32,
    pub audio_duration_seconds: f32,
    pub sample_rate: u32,
    pub analyzed_frames: usize,
    pub dropped_frames: usize,
    pub mapping: Vec<KalimbaTine>,
}

#[derive(Debug, Clone, Copy)]
struct PitchFrame {
    start_time_seconds: f32,
    duration_seconds: f32,
    frequency_hz: f32,
    confidence: f32,
}

#[derive(Debug)]
struct NoteAccumulator {
    tine: u8,
    note: String,
    octave: i8,
    start_time_seconds: f32,
    end_time_seconds: f32,
    frequency_sum: f32,
    confidence_sum: f32,
    frames: usize,
}

pub fn analyze_audio(audio: &AudioBuffer) -> ProcessAudioResponse {
    let (samples, analysis_sample_rate) = prepare_samples(audio);
    let frames = detect_pitch_frames(&samples, analysis_sample_rate);
    let analyzed_frames = frames.len();
    let mut dropped_frames = 0;
    let mut notes = Vec::new();
    let mut current: Option<NoteAccumulator> = None;

    for frame in frames {
        let Some(tine) = map_frequency_to_tine(frame.frequency_hz) else {
            dropped_frames += 1;
            continue;
        };

        if let Some(accumulator) = current.as_mut() {
            let is_continuation = accumulator.tine == tine.tine
                && frame.start_time_seconds
                    <= accumulator.end_time_seconds + frame.duration_seconds;

            if is_continuation {
                accumulator.end_time_seconds = frame.start_time_seconds + frame.duration_seconds;
                accumulator.frequency_sum += frame.frequency_hz;
                accumulator.confidence_sum += frame.confidence;
                accumulator.frames += 1;
                continue;
            }
        }

        if let Some(accumulator) = current.take() {
            notes.push(accumulator.into_note());
        }

        current = Some(NoteAccumulator {
            tine: tine.tine,
            note: tine.note.to_string(),
            octave: tine.octave,
            start_time_seconds: frame.start_time_seconds,
            end_time_seconds: frame.start_time_seconds + frame.duration_seconds,
            frequency_sum: frame.frequency_hz,
            confidence_sum: frame.confidence,
            frames: 1,
        });
    }

    if let Some(accumulator) = current {
        notes.push(accumulator.into_note());
    }

    let confidence = if notes.is_empty() {
        0.0
    } else {
        notes.iter().map(|note| note.confidence).sum::<f32>() / notes.len() as f32
    };

    ProcessAudioResponse {
        notes,
        confidence,
        audio_duration_seconds: audio.duration_seconds,
        sample_rate: audio.sample_rate,
        analyzed_frames,
        dropped_frames,
        mapping: TINE_MAPPING.to_vec(),
    }
}

impl NoteAccumulator {
    fn into_note(self) -> DetectedNote {
        DetectedNote {
            tine: self.tine,
            note: self.note,
            octave: self.octave,
            start_time_seconds: round_seconds(self.start_time_seconds),
            duration_seconds: round_seconds(self.end_time_seconds - self.start_time_seconds),
            frequency_hz: round_frequency(self.frequency_sum / self.frames as f32),
            confidence: round_confidence(self.confidence_sum / self.frames as f32),
        }
    }
}

fn prepare_samples(audio: &AudioBuffer) -> (Vec<f32>, u32) {
    let max_abs = audio
        .samples
        .iter()
        .fold(0.0_f32, |max_abs, sample| max_abs.max(sample.abs()));

    let normalized = if max_abs > 0.0 {
        audio
            .samples
            .iter()
            .map(|sample| sample / max_abs)
            .collect::<Vec<_>>()
    } else {
        audio.samples.clone()
    };

    if audio.sample_rate > TARGET_SAMPLE_RATE {
        (
            linear_resample(&normalized, audio.sample_rate, TARGET_SAMPLE_RATE),
            TARGET_SAMPLE_RATE,
        )
    } else {
        (normalized, audio.sample_rate)
    }
}

fn detect_pitch_frames(samples: &[f32], sample_rate: u32) -> Vec<PitchFrame> {
    if samples.len() < FRAME_SIZE {
        return Vec::new();
    }

    let min_tau = (sample_rate as f32 / MAX_DETECT_FREQUENCY_HZ)
        .floor()
        .max(2.0) as usize;
    let max_tau = (sample_rate as f32 / MIN_DETECT_FREQUENCY_HZ)
        .ceil()
        .min((FRAME_SIZE / 2) as f32) as usize;
    let mut frames = Vec::new();
    let hop_seconds = HOP_SIZE as f32 / sample_rate as f32;

    for start in (0..=(samples.len() - FRAME_SIZE)).step_by(HOP_SIZE) {
        let frame = &samples[start..start + FRAME_SIZE];
        if rms(frame) < MIN_RMS {
            continue;
        }

        if let Some((frequency_hz, confidence)) = yin_pitch(frame, sample_rate, min_tau, max_tau) {
            if confidence >= MIN_CONFIDENCE {
                frames.push(PitchFrame {
                    start_time_seconds: start as f32 / sample_rate as f32,
                    duration_seconds: hop_seconds,
                    frequency_hz,
                    confidence,
                });
            }
        }
    }

    frames
}

fn yin_pitch(
    frame: &[f32],
    sample_rate: u32,
    min_tau: usize,
    max_tau: usize,
) -> Option<(f32, f32)> {
    if max_tau <= min_tau || frame.len() <= max_tau {
        return None;
    }

    let mut difference = vec![0.0_f32; max_tau + 1];
    for tau in 1..=max_tau {
        let mut sum = 0.0;
        for index in 0..(frame.len() - tau) {
            let delta = frame[index] - frame[index + tau];
            sum += delta * delta;
        }
        difference[tau] = sum;
    }

    let mut cmnd = vec![1.0_f32; max_tau + 1];
    let mut running_sum = 0.0;
    for tau in 1..=max_tau {
        running_sum += difference[tau];
        if running_sum > 0.0 {
            cmnd[tau] = difference[tau] * tau as f32 / running_sum;
        }
    }

    let tau = threshold_tau(&cmnd, min_tau, max_tau)?;
    let refined_tau = parabolic_interpolation(&cmnd, tau);
    let frequency_hz = sample_rate as f32 / refined_tau;

    if !(MIN_DETECT_FREQUENCY_HZ..=MAX_DETECT_FREQUENCY_HZ).contains(&frequency_hz) {
        return None;
    }

    let confidence = (1.0 - cmnd[tau]).clamp(0.0, 1.0);
    Some((frequency_hz, confidence))
}

fn threshold_tau(cmnd: &[f32], min_tau: usize, max_tau: usize) -> Option<usize> {
    for tau in min_tau..=max_tau {
        if cmnd[tau] < YIN_THRESHOLD {
            let mut local_tau = tau;
            while local_tau + 1 <= max_tau && cmnd[local_tau + 1] < cmnd[local_tau] {
                local_tau += 1;
            }
            return Some(local_tau);
        }
    }

    (min_tau..=max_tau)
        .min_by(|left, right| cmnd[*left].total_cmp(&cmnd[*right]))
        .filter(|tau| 1.0 - cmnd[*tau] >= MIN_CONFIDENCE)
}

fn parabolic_interpolation(cmnd: &[f32], tau: usize) -> f32 {
    if tau == 0 || tau + 1 >= cmnd.len() {
        return tau as f32;
    }

    let left = cmnd[tau - 1];
    let center = cmnd[tau];
    let right = cmnd[tau + 1];
    let denominator = left - 2.0 * center + right;

    if denominator.abs() < f32::EPSILON {
        tau as f32
    } else {
        tau as f32 + 0.5 * (left - right) / denominator
    }
}

fn linear_resample(samples: &[f32], source_rate: u32, target_rate: u32) -> Vec<f32> {
    if samples.is_empty() || source_rate == target_rate {
        return samples.to_vec();
    }

    let output_len = (samples.len() as f32 * target_rate as f32 / source_rate as f32) as usize;
    let ratio = source_rate as f32 / target_rate as f32;
    let mut output = Vec::with_capacity(output_len);

    for index in 0..output_len {
        let source_position = index as f32 * ratio;
        let left_index = source_position.floor() as usize;
        let right_index = (left_index + 1).min(samples.len() - 1);
        let fraction = source_position - left_index as f32;
        output.push(samples[left_index] * (1.0 - fraction) + samples[right_index] * fraction);
    }

    output
}

fn rms(samples: &[f32]) -> f32 {
    (samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32).sqrt()
}

fn round_seconds(value: f32) -> f32 {
    (value * 1000.0).round() / 1000.0
}

fn round_frequency(value: f32) -> f32 {
    (value * 100.0).round() / 100.0
}

fn round_confidence(value: f32) -> f32 {
    (value * 1000.0).round() / 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    #[test]
    fn detects_d4_sine_wave() {
        let sample_rate = 44_100;
        let duration_seconds = 1.0;
        let samples = sine_wave(293.66, sample_rate, duration_seconds);
        let audio = AudioBuffer {
            samples,
            sample_rate,
            duration_seconds,
        };

        let response = analyze_audio(&audio);

        assert!(!response.notes.is_empty());
        assert_eq!(response.notes[0].note, "D");
        assert_eq!(response.notes[0].octave, 4);
        assert_eq!(response.notes[0].tine, 11);
        assert!(response.confidence > 0.9);
    }

    #[test]
    fn returns_no_notes_for_out_of_range_pitch() {
        let sample_rate = 44_100;
        let duration_seconds = 1.0;
        let samples = sine_wave(659.25, sample_rate, duration_seconds);
        let audio = AudioBuffer {
            samples,
            sample_rate,
            duration_seconds,
        };

        let response = analyze_audio(&audio);

        assert!(response.notes.is_empty());
        assert!(response.dropped_frames > 0);
    }

    fn sine_wave(frequency_hz: f32, sample_rate: u32, duration_seconds: f32) -> Vec<f32> {
        let len = (sample_rate as f32 * duration_seconds) as usize;
        (0..len)
            .map(|sample| (TAU * frequency_hz * sample as f32 / sample_rate as f32).sin())
            .collect()
    }
}
