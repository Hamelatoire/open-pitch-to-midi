use nice_plug::midi::{Channel, Key, VoiceID};
use nice_plug::prelude::*;
use nice_plug_egui::EguiEditorState;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Arc;

pub mod analyzer;
pub mod converter;
mod editor;
pub mod notes;
pub mod pitch;
pub mod tracker;

use analyzer::Range;
use converter::{Converter, Update};
use tracker::{Event, Settings};

/// No note, in the [`Shared`] note fields.
pub const NO_NOTE: i32 = -1;

/// What the audio thread hands to the editor.
pub struct Shared {
    /// The pitch heard as a fractional MIDI note, or a negative number when there's none.
    pub heard: AtomicF32,
    /// The MIDI note being sent, or [`NO_NOTE`].
    pub sending: AtomicI32,
    /// The input level in dBFS.
    pub level_db: AtomicF32,
    /// The frame length of the chosen range in seconds, for the latency readout.
    pub frame_seconds: AtomicF32,
}

pub struct PitchToMidi {
    params: Arc<PitchToMidiParams>,
    editor_state: Arc<EguiEditorState>,
    shared: Arc<Shared>,
    /// Created in `activate()`, once the sample rate is known.
    converter: Option<Converter>,
    out: MidiOut,
}

#[derive(Params)]
pub struct PitchToMidiParams {
    #[id = "range"]
    pub range: EnumParam<Range>,

    /// The input level below which nothing plays.
    #[id = "gate"]
    pub gate: FloatParam,

    #[id = "transpose"]
    pub transpose: IntParam,

    #[id = "channel"]
    pub channel: IntParam,

    /// How much the pluck's loudness sets the velocity. At 0 every note has the same velocity.
    #[id = "velocity-sense"]
    pub velocity_sensitivity: FloatParam,

    /// Whether plucking the sounding note again sends a new note.
    #[id = "retrigger"]
    pub retrigger: BoolParam,

    /// Sends pitch bend that follows bends and vibrato.
    #[id = "pitch-bend"]
    pub pitch_bend: BoolParam,

    /// The synth's pitch bend range, which must match for bends to land in tune.
    #[id = "bend-range"]
    pub bend_range: IntParam,

    /// Silences the guitar, so only the synth is heard.
    #[id = "mute"]
    pub mute: BoolParam,
}

impl Default for PitchToMidiParams {
    fn default() -> Self {
        Self {
            range: EnumParam::new("Range", Range::GuitarFromD2),
            gate: FloatParam::new(
                "Gate",
                -50.0,
                FloatRange::Linear {
                    min: -80.0,
                    max: -10.0,
                },
            )
            .with_step_size(0.5)
            .with_unit(" dB"),
            transpose: IntParam::new("Transpose", 0, IntRange::Linear { min: -36, max: 36 })
                .with_unit(" st"),
            channel: IntParam::new("MIDI channel", 1, IntRange::Linear { min: 1, max: 16 }),
            velocity_sensitivity: FloatParam::new(
                "Velocity sensitivity",
                1.0,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            )
            .with_unit("%")
            .with_value_to_string(formatters::v2s_f32_percentage(0))
            .with_string_to_value(formatters::s2v_f32_percentage()),
            retrigger: BoolParam::new("Retrigger", true),
            pitch_bend: BoolParam::new("Pitch bend", false),
            bend_range: IntParam::new("Bend range", 2, IntRange::Linear { min: 1, max: 24 })
                .with_unit(" st"),
            mute: BoolParam::new("Mute guitar", false),
        }
    }
}

impl Default for PitchToMidi {
    fn default() -> Self {
        Self {
            params: Arc::new(PitchToMidiParams::default()),
            editor_state: editor::default_state(),
            shared: Arc::new(Shared {
                heard: AtomicF32::new(-1.0),
                sending: AtomicI32::new(NO_NOTE),
                level_db: AtomicF32::new(util::MINUS_INFINITY_DB),
                frame_seconds: AtomicF32::new(0.0),
            }),
            converter: None,
            out: MidiOut::default(),
        }
    }
}

/// Velocity for every note when velocity sensitivity is 0.
const FIXED_VELOCITY: f32 = 0.8;
/// The centre of nih-plug's pitch bend range, where it runs from 0 to 1.
const BEND_CENTRE: f32 = 0.5;
/// Bend changes smaller than this aren't sent: about 4 steps of MIDI's 14-bit bend.
const BEND_EPSILON: f32 = 4.0 / 16384.0;

/// The MIDI side: what has been sent, so note-offs and bends always match it even when the
/// transpose or channel changes while a note sounds.
#[derive(Default)]
struct MidiOut {
    /// The note and channel (0-15) sounding on the synth.
    sounding: Option<(u8, u8)>,
    /// The last bend sent and its channel, while off centre.
    bend: Option<(f32, u8)>,
    /// Set by `reset()`: stop whatever was sounding at the start of the next block.
    release_on_next_block: bool,
}

/// Sends an event to the host. A host whose event buffer is full drops it, as it would anyway.
fn send(context: &mut impl ProcessContext<PitchToMidi>, event: NoteEvent<()>) {
    let _ = context.try_send_event(event);
}

impl MidiOut {
    fn note_off(&mut self, timing: u32, context: &mut impl ProcessContext<PitchToMidi>) {
        if let Some((note, channel)) = self.sounding.take() {
            send(
                context,
                NoteEvent::NoteOff {
                    timing,
                    voice_id: VoiceID::Wildcard,
                    channel: Channel::Number(channel),
                    key: Key::Number(note),
                    velocity: 0.0,
                },
            );
        }
    }

    fn send_bend(
        &mut self,
        value: f32,
        channel: u8,
        timing: u32,
        context: &mut impl ProcessContext<PitchToMidi>,
    ) {
        if let Some((_, old)) = self.bend.filter(|(_, c)| *c != channel) {
            // The channel changed: leave the old one centred.
            send(
                context,
                NoteEvent::MidiPitchBend {
                    timing,
                    channel: old,
                    value: BEND_CENTRE,
                },
            );
            self.bend = None;
        }
        let current = self.bend.map_or(BEND_CENTRE, |(v, _)| v);
        let unchanged = if value == BEND_CENTRE {
            current == BEND_CENTRE
        } else {
            (current - value).abs() < BEND_EPSILON
        };
        if unchanged {
            return;
        }
        send(
            context,
            NoteEvent::MidiPitchBend {
                timing,
                channel,
                value,
            },
        );
        self.bend = (value != BEND_CENTRE).then_some((value, channel));
    }

    fn apply(
        &mut self,
        update: &Update,
        timing: u32,
        params: &PitchToMidiParams,
        context: &mut impl ProcessContext<PitchToMidi>,
    ) {
        let channel = (params.channel.value() - 1).clamp(0, 15) as u8;
        let bend_value = if params.pitch_bend.value() && update.note.is_some() {
            let range = params.bend_range.value().max(1) as f32;
            BEND_CENTRE + 0.5 * (update.bend / range).clamp(-1.0, 1.0)
        } else {
            BEND_CENTRE
        };

        for event in update.events.iter() {
            match event {
                Event::NoteOff => self.note_off(timing, context),
                Event::NoteOn { note, velocity } => {
                    self.note_off(timing, context);
                    let out = note + params.transpose.value();
                    if !(0..=127).contains(&out) {
                        continue;
                    }
                    let sense = params.velocity_sensitivity.value();
                    let velocity = FIXED_VELOCITY + (velocity - FIXED_VELOCITY) * sense;
                    // The bend goes first, so the note starts at the right pitch.
                    self.send_bend(bend_value, channel, timing, context);
                    send(
                        context,
                        NoteEvent::NoteOn {
                            timing,
                            voice_id: VoiceID::Wildcard,
                            channel: Channel::Number(channel),
                            key: Key::Number(out as u8),
                            velocity,
                        },
                    );
                    self.sounding = Some((out as u8, channel));
                }
            }
        }

        // Follow the bend while the note sounds, and centre it once the note stops or bend is
        // turned off. A note that didn't sound (transposed out of range) has no bend.
        let value = if self.sounding.is_some() {
            bend_value
        } else {
            BEND_CENTRE
        };
        let channel = self.sounding.map_or(channel, |(_, c)| c);
        self.send_bend(value, channel, timing, context);
    }
}

impl Plugin for PitchToMidi {
    const NAME: &'static str = "Pitch to MIDI";
    const VENDOR: &'static str = "hamelatoire";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            ..AudioIOLayout::const_default()
        },
    ];

    // `MidiCCs` rather than `Basic`, because pitch bend is a channel message.
    const MIDI_OUTPUT: MidiConfig = MidiConfig::MidiCCs;
    const SAMPLE_ACCURATE_AUTOMATION: bool = false;

    type Editor = editor::Editor;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        editor::create(self.editor_state.clone(), self.params.clone(), self.shared.clone())
    }

    fn activate(
        &mut self,
        _audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        _context: &mut impl ActivateContext<Self>,
    ) -> bool {
        self.converter = Some(Converter::new(buffer_config.sample_rate));
        true
    }

    fn reset(&mut self) {
        if let Some(converter) = self.converter.as_mut() {
            converter.reset();
        }
        self.out.release_on_next_block = true;
        self.shared.heard.store(-1.0, Ordering::Relaxed);
        self.shared.sending.store(NO_NOTE, Ordering::Relaxed);
        self.shared
            .level_db
            .store(util::MINUS_INFINITY_DB, Ordering::Relaxed);
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let Some(converter) = self.converter.as_mut() else {
            return ProcessStatus::Normal;
        };
        let params = &*self.params;
        let out = &mut self.out;
        let shared = &*self.shared;

        if out.release_on_next_block {
            out.release_on_next_block = false;
            out.note_off(0, context);
            if let Some((_, channel)) = out.bend {
                out.send_bend(BEND_CENTRE, channel, 0, context);
            }
        }

        let range = params.range.value();
        let settings = Settings {
            gate_db: params.gate.value(),
            retrigger: params.retrigger.value(),
        };
        let mute = params.mute.value();
        shared
            .frame_seconds
            .store(converter.analyzer().frame_seconds(range), Ordering::Relaxed);

        for (i, mut samples) in buffer.iter_samples().enumerate() {
            let channels = samples.len() as f32;
            let mono = samples.iter_mut().map(|s| *s).sum::<f32>() / channels;
            if mute {
                for s in samples.iter_mut() {
                    *s = 0.0;
                }
            }

            if let Some(update) = converter.push(mono, range, &settings) {
                out.apply(&update, i as u32, params, context);
                let heard = update
                    .reading
                    .midi
                    .filter(|_| update.reading.level_db >= settings.gate_db);
                shared.heard.store(heard.unwrap_or(-1.0), Ordering::Relaxed);
                shared.sending.store(
                    out.sounding.map_or(NO_NOTE, |(n, _)| n as i32),
                    Ordering::Relaxed,
                );
                shared
                    .level_db
                    .store(update.reading.level_db, Ordering::Relaxed);
            }
        }

        ProcessStatus::Normal
    }
}

impl ClapPlugin for PitchToMidi {
    const CLAP_ID: &'static str = "com.hamelatoire.pitch-to-midi";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Turns a guitar or bass into a MIDI controller");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Utility,
        ClapFeature::Mono,
        ClapFeature::Stereo,
    ];
}

impl Vst3Plugin for PitchToMidi {
    const VST3_CLASS_ID: [u8; 16] = *b"HamelatoireP2Mid";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Tools];
}

nice_export_clap!(PitchToMidi);
nice_export_vst3!(PitchToMidi);
