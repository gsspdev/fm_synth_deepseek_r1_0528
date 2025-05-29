use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SampleRate, StreamConfig};
use hound::{WavSpec, WavWriter};
use std::f32::consts::PI;
use std::sync::{Arc, Mutex};
use std::time::Duration;

// FM Synthesizer structure
struct FMSynth {
    sample_rate: u32,
    carrier_freq: f32,
    modulator_freq: f32,
    modulation_index: f32,
    carrier_phase: f32,
    modulator_phase: f32,
    envelope: Envelope,
}

// Simple ADSR envelope
struct Envelope {
    attack: f32,
    decay: f32,
    sustain_level: f32,
    release: f32,
    state: EnvelopeState,
    time: f32,
}

enum EnvelopeState {
    Idle,
    Attack,
    Decay,
    Sustain,
    Release,
}

impl FMSynth {
    fn new(sample_rate: u32) -> Self {
        FMSynth {
            sample_rate,
            carrier_freq: 440.0, // A4 note
            modulator_freq: 220.0,
            modulation_index: 5.0,
            carrier_phase: 0.0,
            modulator_phase: 0.0,
            envelope: Envelope {
                attack: 0.05,
                decay: 0.1,
                sustain_level: 0.7,
                release: 0.2,
                state: EnvelopeState::Idle,
                time: 0.0,
            },
        }
    }

    fn set_frequency(&mut self, carrier: f32, modulator: f32) {
        self.carrier_freq = carrier;
        self.modulator_freq = modulator;
    }

    fn set_modulation_index(&mut self, index: f32) {
        self.modulation_index = index;
    }

    fn note_on(&mut self) {
        self.envelope.state = EnvelopeState::Attack;
        self.envelope.time = 0.0;
    }

    fn note_off(&mut self) {
        if !matches!(self.envelope.state, EnvelopeState::Idle) {
            self.envelope.state = EnvelopeState::Release;
            self.envelope.time = 0.0;
        }
    }

    fn process(&mut self) -> f32 {
        // Calculate phase increments
        let carrier_phase_inc = 2.0 * PI * self.carrier_freq / self.sample_rate as f32;
        let modulator_phase_inc = 2.0 * PI * self.modulator_freq / self.sample_rate as f32;

        // Update modulator phase and calculate modulation
        self.modulator_phase = (self.modulator_phase + modulator_phase_inc) % (2.0 * PI);
        let modulation = self.modulation_index * self.modulator_phase.sin();

        // Update carrier phase with modulation
        self.carrier_phase = (self.carrier_phase + carrier_phase_inc + modulation) % (2.0 * PI);

        // Generate carrier signal
        let sample = self.carrier_phase.sin();

        // Apply envelope
        let envelope_value = self.envelope.process(1.0 / self.sample_rate as f32);
        sample * envelope_value
    }
}

impl Envelope {
    fn process(&mut self, delta_time: f32) -> f32 {
        self.time += delta_time;

        match self.state {
            EnvelopeState::Idle => 0.0,
            EnvelopeState::Attack => {
                if self.time >= self.attack {
                    self.state = EnvelopeState::Decay;
                    self.time = 0.0;
                    self.process(delta_time)
                } else {
                    self.time / self.attack
                }
            }
            EnvelopeState::Decay => {
                if self.time >= self.decay {
                    self.state = EnvelopeState::Sustain;
                    self.time = 0.0;
                    self.process(delta_time)
                } else {
                    1.0 - (1.0 - self.sustain_level) * (self.time / self.decay)
                }
            }
            EnvelopeState::Sustain => self.sustain_level,
            EnvelopeState::Release => {
                if self.time >= self.release {
                    self.state = EnvelopeState::Idle;
                    0.0
                } else {
                    self.sustain_level * (1.0 - self.time / self.release)
                }
            }
        }
    }
}

// Function to generate a WAV file with FM synthesis
pub fn generate_fm_wav(
    filename: &str,
    duration_secs: f32,
) -> Result<(), Box<dyn std::error::Error>> {
    let spec = WavSpec {
        channels: 1,
        sample_rate: 44100,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };

    let mut writer = WavWriter::create(filename, spec)?;
    let mut synth = FMSynth::new(spec.sample_rate);

    // Example parameters for a bell-like sound
    synth.set_frequency(440.0, 550.0);
    synth.set_modulation_index(10.0);
    synth.note_on();

    let sample_count = (duration_secs * spec.sample_rate as f32) as usize;

    for _ in 0..sample_count {
        let sample = synth.process();
        let amplitude = i16::MAX as f32;
        writer.write_sample((sample * amplitude) as i16)?;
    }

    writer.finalize()?;
    Ok(())
}

// Real-time audio output
pub fn run_fm_synth() -> Result<(), anyhow::Error> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .expect("no output device available");
    let config = device.default_output_config()?;

    let sample_rate = config.sample_rate().0;
    let channels = config.channels() as usize;

    let synth = Arc::new(Mutex::new(FMSynth::new(sample_rate)));
    let synth_clone = synth.clone();

    // Example: Trigger a note after 1 second
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(1));
        synth_clone.lock().unwrap().note_on();
        std::thread::sleep(Duration::from_secs(1));
        synth_clone.lock().unwrap().note_off();
    });

    let err_fn = |err| eprintln!("an error occurred on stream: {}", err);

    let stream = match config.sample_format() {
        SampleFormat::F32 => device.build_output_stream(
            &config.into(),
            move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
                let mut synth = synth.lock().unwrap();
                for frame in data.chunks_mut(channels) {
                    let sample = synth.process();
                    for sample_out in frame.iter_mut() {
                        *sample_out = Sample::from_sample(sample);
                    }
                }
            },
            err_fn,
            None,
        )?,
        _ => panic!("Unsupported sample format"),
    };

    stream.play()?;
    std::thread::sleep(Duration::from_secs(3));

    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("Generating FM synthesis WAV file...");
    generate_fm_wav("fm_synth.wav", 3.0)?;

    println!("Running real-time FM synth (you should hear a note after 1 second)...");
    run_fm_synth()?;

    Ok(())
}
