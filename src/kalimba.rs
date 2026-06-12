use serde::Serialize;

pub const MIN_KALIMBA_MIDI: i32 = 38; // D2
pub const MAX_KALIMBA_MIDI: i32 = 74; // D5

#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
pub struct KalimbaTine {
    pub tine: u8,
    pub note: &'static str,
    pub octave: i8,
    pub midi: i32,
    pub frequency_hz: f32,
}

// The prompt did not include the referenced mapping table. A pure D major
// pentatonic D2-D5 table has 16 unique notes, so this default adds C#5 as the
// 17th bridge tine while keeping every pitch in the requested D2-D5 range.
pub const TINE_MAPPING: [KalimbaTine; 17] = [
    tine(1, "D", 2, 38),
    tine(2, "E", 2, 40),
    tine(3, "F#", 2, 42),
    tine(4, "A", 2, 45),
    tine(5, "B", 2, 47),
    tine(6, "D", 3, 50),
    tine(7, "E", 3, 52),
    tine(8, "F#", 3, 54),
    tine(9, "A", 3, 57),
    tine(10, "B", 3, 59),
    tine(11, "D", 4, 62),
    tine(12, "E", 4, 64),
    tine(13, "F#", 4, 66),
    tine(14, "A", 4, 69),
    tine(15, "B", 4, 71),
    tine(16, "C#", 5, 73),
    tine(17, "D", 5, 74),
];

const fn tine(tine: u8, note: &'static str, octave: i8, midi: i32) -> KalimbaTine {
    KalimbaTine {
        tine,
        note,
        octave,
        midi,
        frequency_hz: midi_to_frequency_const(midi),
    }
}

const fn midi_to_frequency_const(midi: i32) -> f32 {
    // Const powf is not stable; these values are overwritten by runtime
    // calculations in response payloads and kept here for serializable docs.
    match midi {
        38 => 73.42,
        40 => 82.41,
        42 => 92.50,
        45 => 110.00,
        47 => 123.47,
        50 => 146.83,
        52 => 164.81,
        54 => 185.00,
        57 => 220.00,
        59 => 246.94,
        62 => 293.66,
        64 => 329.63,
        66 => 369.99,
        69 => 440.00,
        71 => 493.88,
        73 => 554.37,
        74 => 587.33,
        _ => 0.0,
    }
}

pub fn frequency_to_midi(frequency_hz: f32) -> Option<i32> {
    if frequency_hz.is_finite() && frequency_hz > 0.0 {
        Some((69.0 + 12.0 * (frequency_hz / 440.0).log2()).round() as i32)
    } else {
        None
    }
}

pub fn midi_to_frequency(midi: i32) -> f32 {
    440.0 * 2.0_f32.powf((midi as f32 - 69.0) / 12.0)
}

pub fn note_name_for_midi(midi: i32) -> (&'static str, i8) {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];

    let index = midi.rem_euclid(12) as usize;
    let octave = (midi / 12 - 1) as i8;
    (NAMES[index], octave)
}

pub fn map_frequency_to_tine(frequency_hz: f32) -> Option<KalimbaTine> {
    let midi = frequency_to_midi(frequency_hz)?;
    if !(MIN_KALIMBA_MIDI..=MAX_KALIMBA_MIDI).contains(&midi) {
        return None;
    }

    TINE_MAPPING
        .iter()
        .min_by_key(|tine| (midi - tine.midi).abs())
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_exact_d2_to_first_tine() {
        let tine = map_frequency_to_tine(73.42).expect("D2 should map");

        assert_eq!(tine.tine, 1);
        assert_eq!(tine.note, "D");
        assert_eq!(tine.octave, 2);
    }

    #[test]
    fn drops_notes_outside_d2_to_d5() {
        assert!(map_frequency_to_tine(65.41).is_none());
        assert!(map_frequency_to_tine(659.25).is_none());
    }

    #[test]
    fn maps_a4_to_fourteenth_tine() {
        let tine = map_frequency_to_tine(440.0).expect("A4 should map");

        assert_eq!(tine.tine, 14);
    }
}
