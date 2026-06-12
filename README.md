# KalimbaKats

Rust backend for converting uploaded song audio into kalimba tablature notes.

## Backend MVP

### Run

```bash
cargo run
```

The server listens on `127.0.0.1:8080` by default. Override with:

```bash
BIND_ADDRESS=0.0.0.0:8080 cargo run
```

### Process audio

`POST /api/process-audio`

- Content type: `multipart/form-data`
- File field: `file`
- Max upload size: 10MB
- Supported input: MP3 and WAV via Symphonia

Example:

```bash
curl -F "file=@melody.mp3" http://127.0.0.1:8080/api/process-audio
```

Response:

```json
{
  "notes": [
    {
      "tine": 11,
      "note": "D",
      "octave": 4,
      "start_time_seconds": 0.046,
      "duration_seconds": 0.929,
      "frequency_hz": 293.66,
      "confidence": 0.982
    }
  ],
  "confidence": 0.982,
  "audio_duration_seconds": 1.0,
  "sample_rate": 44100,
  "analyzed_frames": 20,
  "dropped_frames": 0,
  "mapping": [
    {
      "tine": 1,
      "note": "D",
      "octave": 2,
      "midi": 38,
      "frequency_hz": 73.42
    }
  ]
}
```

`mapping` contains the full active tine table in live responses.

### Current tine mapping

The original prompt referenced a mapping table but did not include one. A pure
D major pentatonic D2-D5 table has 16 unique notes, so the current default adds
C#5 as a 17th bridge tine while keeping the requested D2-D5 playable range.
Replace `TINE_MAPPING` in `src/kalimba.rs` when the exact instrument chart is
available.

| Tine | Note |
| ---: | :--- |
| 1 | D2 |
| 2 | E2 |
| 3 | F#2 |
| 4 | A2 |
| 5 | B2 |
| 6 | D3 |
| 7 | E3 |
| 8 | F#3 |
| 9 | A3 |
| 10 | B3 |
| 11 | D4 |
| 12 | E4 |
| 13 | F#4 |
| 14 | A4 |
| 15 | B4 |
| 16 | C#5 |
| 17 | D5 |

## Implementation notes

- Audio decode: Symphonia handles MP3/WAV in-process without requiring FFmpeg.
- Pitch detection: a pure-Rust YIN-style detector extracts monophonic pitch
  frames, then the mapper quantizes detected frequencies to the nearest tine.
- Range handling: detected pitches outside D2-D5 are dropped from returned tabs
  and counted in `dropped_frames`.
- Accuracy target: this MVP is aimed at clean monophonic melodies. Polyphonic
  instrumental mixes will need source separation or melody extraction before
  pitch detection to reliably hit higher accuracy.

## Library recommendations

- Prefer a pure Rust pipeline for the MVP. Symphonia plus an in-process YIN
  detector keeps deployment simple, avoids Python/FFI overhead, and is adequate
  for monophonic melody validation.
- Use librosa later for offline experimentation, benchmarking, or advanced
  melody extraction. Shipping librosa behind Rust means adding Python runtime
  management and cross-language failure modes.
- FFmpeg is useful if you need broad real-world codec coverage, resampling,
  trimming, or normalization. For MP3/WAV-only MVP uploads, Symphonia avoids an
  external binary dependency.
