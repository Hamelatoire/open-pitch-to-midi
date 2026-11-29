//! Note names.

const NAMES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

/// The note's letter without the octave, such as `"F#"`.
pub fn note_letter(midi: i32) -> &'static str {
    NAMES[midi.rem_euclid(12) as usize]
}

/// The note's octave in scientific pitch notation, where middle C (MIDI 60) is C4.
pub fn note_octave(midi: i32) -> i32 {
    midi.div_euclid(12) - 1
}

pub fn note_name(midi: i32) -> String {
    format!("{}{}", note_letter(midi), note_octave(midi))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_notes_in_scientific_pitch() {
        assert_eq!(note_name(69), "A4");
        assert_eq!(note_name(60), "C4");
        assert_eq!(note_name(40), "E2");
        assert_eq!(note_name(23), "B0");
        assert_eq!(note_name(66), "F#4");
    }
}
