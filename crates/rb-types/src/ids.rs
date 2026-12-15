//! Stable identifiers and catalog metadata (frozen contracts).

use serde::{Deserialize, Serialize};

/// Maximum front-panel knobs any amp model exposes.
pub const MAX_AMP_KNOBS: usize = 7;
/// Maximum normalized parameters any pedal exposes.
pub const MAX_PEDAL_PARAMS: usize = 6;

/// A front-panel control descriptor. `slug` is the stable key used by presets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KnobSpec {
    pub label: &'static str,
    pub slug: &'static str,
    pub default: f32,
}

/// A pedal parameter descriptor (normalized `0.0..=1.0`).
pub type ParamSpec = KnobSpec;

/// The 7 golden-era amplifier models.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum AmpId {
    Plexi = 0,
    Jcm800 = 1,
    Hiwatt = 2,
    Vox = 3,
    Supro = 4,
    Tweed = 5,
    Twin = 6,
}

const fn k(label: &'static str, slug: &'static str, default: f32) -> KnobSpec {
    KnobSpec {
        label,
        slug,
        default,
    }
}

const K_PLEXI: &[KnobSpec] = &[
    k("VOL II", "gain", 0.75),
    k("VOL I", "normal", 0.0),
    k("BASS", "bass", 1.0),
    k("MID", "mid", 0.0),
    k("TREBLE", "treble", 0.65),
    k("PRESENCE", "presence", 0.40),
];

const K_JCM800: &[KnobSpec] = &[
    k("GAIN", "gain", 0.75),
    k("BASS", "bass", 1.0),
    k("MID", "mid", 0.0),
    k("TREBLE", "treble", 0.65),
    k("PRESENCE", "presence", 0.40),
    k("MASTER", "master", 0.55),
];

const K_HIWATT: &[KnobSpec] = &[
    k("BRILL", "gain", 0.75),
    k("NORMAL", "normal", 0.0),
    k("BASS", "bass", 1.0),
    k("TREBLE", "treble", 0.65),
    k("MIDDLE", "mid", 0.0),
    k("PRESENCE", "presence", 0.40),
    k("MASTER", "master", 0.55),
];

const K_VOX: &[KnobSpec] = &[
    k("TOP BOOST", "gain", 0.75),
    k("BASS", "bass", 1.0),
    k("TREBLE", "treble", 0.65),
    k("CUT", "cut", 0.0),
];

const K_SUPRO: &[KnobSpec] = &[k("VOLUME", "gain", 0.70), k("TONE", "treble", 0.55)];

const K_TWEED: &[KnobSpec] = &[k("VOLUME", "gain", 0.72), k("TONE", "treble", 0.60)];

const K_TWIN: &[KnobSpec] = &[
    k("VOLUME", "gain", 0.75),
    k("TREBLE", "treble", 0.65),
    k("MIDDLE", "mid", 0.0),
    k("BASS", "bass", 1.0),
    k("REVERB", "reverb", 0.0),
    k("SPEED", "speed", 0.0),
    k("INTENSITY", "intensity", 0.0),
];

impl AmpId {
    pub const ALL: [Self; 7] = [
        Self::Plexi,
        Self::Jcm800,
        Self::Hiwatt,
        Self::Vox,
        Self::Supro,
        Self::Tweed,
        Self::Twin,
    ];

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Jcm800,
            2 => Self::Hiwatt,
            3 => Self::Vox,
            4 => Self::Supro,
            5 => Self::Tweed,
            6 => Self::Twin,
            _ => Self::Plexi,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Plexi => "Marshall Plexi",
            Self::Jcm800 => "Marshall JCM800",
            Self::Hiwatt => "Hiwatt DR103",
            Self::Vox => "Vox AC30",
            Self::Supro => "Supro Combo",
            Self::Tweed => "Tweed Deluxe",
            Self::Twin => "Fender Twin Reverb",
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            Self::Plexi => "PLEXI",
            Self::Jcm800 => "JCM800",
            Self::Hiwatt => "DR103",
            Self::Vox => "AC30",
            Self::Supro => "SUPRO",
            Self::Tweed => "TWEED",
            Self::Twin => "TWIN",
        }
    }

    /// Mains hum frequency (50 Hz UK, 60 Hz US).
    pub fn mains_hz(self) -> f32 {
        match self {
            Self::Plexi | Self::Jcm800 | Self::Hiwatt | Self::Vox => 50.0,
            Self::Supro | Self::Tweed | Self::Twin => 60.0,
        }
    }

    pub fn next(self) -> Self {
        let i = (self as usize + 1) % Self::ALL.len();
        Self::ALL[i]
    }

    pub fn prev(self) -> Self {
        let i = (self as usize + Self::ALL.len() - 1) % Self::ALL.len();
        Self::ALL[i]
    }

    pub fn controls(self) -> &'static [KnobSpec] {
        match self {
            Self::Plexi => K_PLEXI,

            Self::Jcm800 => K_JCM800,

            Self::Hiwatt => K_HIWATT,

            Self::Vox => K_VOX,

            Self::Supro => K_SUPRO,

            Self::Tweed => K_TWEED,

            Self::Twin => K_TWIN,
        }
    }

    pub fn knob_count(self) -> usize {
        self.controls().len()
    }

    pub fn knob_slot(self, slug: &str) -> Option<usize> {
        self.controls().iter().position(|c| c.slug == slug)
    }

    pub fn default_knobs(self) -> [f32; MAX_AMP_KNOBS] {
        let mut out = [0.0; MAX_AMP_KNOBS];
        for (slot, spec) in self.controls().iter().enumerate() {
            out[slot] = spec.default;
        }
        out
    }
}

/// The 6 golden-era cabinets plus the external IR slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum CabId {
    Marshall = 0,
    Wem = 1,
    Vox = 2,
    Fender = 3,
    Supro = 4,
    Tweed = 5,
    ExternalIr = 6,
}

impl CabId {
    pub const ALL: [Self; 6] = [
        Self::Marshall,
        Self::Wem,
        Self::Vox,
        Self::Fender,
        Self::Supro,
        Self::Tweed,
    ];

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Wem,
            2 => Self::Vox,
            3 => Self::Fender,
            4 => Self::Supro,
            5 => Self::Tweed,
            6 => Self::ExternalIr,
            _ => Self::Marshall,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Marshall => "Marshall 4x12 (GB)",
            Self::Wem => "WEM 4x12 (Fane)",
            Self::Vox => "Vox 2x12 (Alnico Blue)",
            Self::Fender => "Fender 2x12 (Jensen)",
            Self::Supro => "Supro 1x10",
            Self::Tweed => "Tweed 1x12",
            Self::ExternalIr => "External IR",
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            Self::Marshall => "MARSHALL 4x12",
            Self::Wem => "WEM 4x12",
            Self::Vox => "VOX 2x12",
            Self::Fender => "FENDER 2x12",
            Self::Supro => "SUPRO 1x10",
            Self::Tweed => "TWEED 1x12",
            Self::ExternalIr => "EXT IR",
        }
    }

    /// Realistic aspect ratio (width / height) used by the UI hardware widget.
    pub fn aspect_width(self) -> f32 {
        match self {
            Self::Marshall | Self::Wem => 1.45,
            Self::Vox | Self::Fender => 1.05,
            Self::Supro | Self::Tweed => 0.72,
            Self::ExternalIr => 1.20,
        }
    }

    /// Speaker fundamental resonance `(fs Hz, q)` for the cabinet/amp load model.
    pub fn speaker_load(self) -> (f32, f32) {
        match self {
            Self::Marshall => (92.0, 0.75),
            Self::Wem => (88.0, 1.10),
            Self::Vox => (80.0, 1.30),
            Self::Fender => (76.0, 0.80),
            Self::Supro => (110.0, 1.00),
            Self::Tweed => (96.0, 0.90),
            Self::ExternalIr => (92.0, 0.85),
        }
    }

    pub fn next_builtin(self) -> Self {
        match self {
            Self::Marshall => Self::Wem,
            Self::Wem => Self::Vox,
            Self::Vox => Self::Fender,
            Self::Fender => Self::Supro,
            Self::Supro => Self::Tweed,
            Self::Tweed | Self::ExternalIr => Self::Marshall,
        }
    }
}

/// The 12 classic stompboxes in V1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum PedalId {
    NoiseGate = 0,
    Wah = 1,
    Compressor = 2,
    Fuzz = 3,
    TubeScreamer = 4,
    CleanBoost = 5,
    Phaser = 6,
    Flanger = 7,
    Chorus = 8,
    Rotary = 9,
    Delay = 10,
    Reverb = 11,
}

impl PedalId {
    pub const ALL: [Self; 12] = [
        Self::NoiseGate,
        Self::Wah,
        Self::Compressor,
        Self::Fuzz,
        Self::TubeScreamer,
        Self::CleanBoost,
        Self::Phaser,
        Self::Flanger,
        Self::Chorus,
        Self::Rotary,
        Self::Delay,
        Self::Reverb,
    ];

    pub fn from_u8(v: u8) -> Self {
        Self::ALL[(v as usize) % Self::ALL.len()]
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::NoiseGate => "Noise Gate",
            Self::Wah => "Wah",
            Self::Compressor => "Compressor",
            Self::Fuzz => "Fuzz",
            Self::TubeScreamer => "TS-808",
            Self::CleanBoost => "Clean Boost",
            Self::Phaser => "Phaser",
            Self::Flanger => "Flanger",
            Self::Chorus => "Chorus",
            Self::Rotary => "Rotary",
            Self::Delay => "Delay",
            Self::Reverb => "Reverb",
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            Self::NoiseGate => "GATE",
            Self::Wah => "WAH",
            Self::Compressor => "COMP",
            Self::Fuzz => "FUZZ",
            Self::TubeScreamer => "TS808",
            Self::CleanBoost => "BOOST",
            Self::Phaser => "PHASER",
            Self::Flanger => "FLANGER",
            Self::Chorus => "CHORUS",
            Self::Rotary => "ROTARY",
            Self::Delay => "DELAY",
            Self::Reverb => "REVERB",
        }
    }

    /// True for mono-in/mono-out pedals (stereo inputs are summed to mono).
    pub fn is_mono(self) -> bool {
        matches!(
            self,
            Self::NoiseGate
                | Self::Wah
                | Self::Compressor
                | Self::Fuzz
                | Self::TubeScreamer
                | Self::CleanBoost
        )
    }

    pub fn params(self) -> &'static [ParamSpec] {
        use ParamSpec as P;
        const NG: &[P] = &[
            P {
                label: "THRESH",
                slug: "threshold",
                default: 0.20,
            },
            P {
                label: "RELEASE",
                slug: "release",
                default: 0.30,
            },
        ];
        const WAH: &[P] = &[
            P {
                label: "FREQ",
                slug: "freq",
                default: 0.40,
            },
            P {
                label: "SENS",
                slug: "sens",
                default: 0.55,
            },
            P {
                label: "Q",
                slug: "q",
                default: 0.50,
            },
            P {
                label: "MIX",
                slug: "mix",
                default: 0.90,
            },
        ];
        const CMP: &[P] = &[
            P {
                label: "SUSTAIN",
                slug: "sustain",
                default: 0.40,
            },
            P {
                label: "ATTACK",
                slug: "attack",
                default: 0.30,
            },
            P {
                label: "LEVEL",
                slug: "level",
                default: 0.50,
            },
            P {
                label: "VOICE",
                slug: "voice",
                default: 0.00,
            },
        ];
        const FZ: &[P] = &[
            P {
                label: "FUZZ",
                slug: "fuzz",
                default: 0.70,
            },
            P {
                label: "TONE",
                slug: "tone",
                default: 0.50,
            },
            P {
                label: "LEVEL",
                slug: "level",
                default: 0.60,
            },
            P {
                label: "TYPE",
                slug: "type",
                default: 0.00,
            },
            P {
                label: "GUITAR",
                slug: "guitar",
                default: 1.00,
            },
            P {
                label: "MODEL",
                slug: "model",
                default: 0.00,
            },
        ];
        const TS: &[P] = &[
            P {
                label: "DRIVE",
                slug: "drive",
                default: 0.45,
            },
            P {
                label: "TONE",
                slug: "tone",
                default: 0.60,
            },
            P {
                label: "LEVEL",
                slug: "level",
                default: 0.70,
            },
        ];
        const BOOST: &[P] = &[
            P {
                label: "GAIN",
                slug: "gain",
                default: 0.40,
            },
            P {
                label: "TREBLE",
                slug: "treble",
                default: 0.50,
            },
            P {
                label: "BASS",
                slug: "bass",
                default: 0.50,
            },
        ];
        const PHASER: &[P] = &[
            P {
                label: "RATE",
                slug: "rate",
                default: 0.30,
            },
            P {
                label: "DEPTH",
                slug: "depth",
                default: 0.70,
            },
            P {
                label: "FEEDBACK",
                slug: "feedback",
                default: 0.40,
            },
            P {
                label: "MIX",
                slug: "mix",
                default: 0.50,
            },
            P {
                label: "TYPE",
                slug: "type",
                default: 0.00,
            },
        ];
        const FLANGER: &[P] = &[
            P {
                label: "RATE",
                slug: "rate",
                default: 0.30,
            },
            P {
                label: "DEPTH",
                slug: "depth",
                default: 0.55,
            },
            P {
                label: "FEEDBACK",
                slug: "feedback",
                default: 0.35,
            },
            P {
                label: "MIX",
                slug: "mix",
                default: 0.50,
            },
            P {
                label: "TYPE",
                slug: "type",
                default: 0.00,
            },
        ];
        const CHORUS: &[P] = &[
            P {
                label: "RATE",
                slug: "rate",
                default: 0.25,
            },
            P {
                label: "DEPTH",
                slug: "depth",
                default: 0.50,
            },
            P {
                label: "MIX",
                slug: "mix",
                default: 0.50,
            },
        ];
        const ROTARY: &[P] = &[
            P {
                label: "SPEED",
                slug: "speed",
                default: 0.00,
            },
            P {
                label: "RAMP",
                slug: "ramp",
                default: 0.35,
            },
            P {
                label: "DEPTH",
                slug: "depth",
                default: 0.55,
            },
            P {
                label: "MIX",
                slug: "mix",
                default: 0.30,
            },
            P {
                label: "BALANCE",
                slug: "balance",
                default: 0.50,
            },
        ];
        const DELAY: &[P] = &[
            P {
                label: "TIME",
                slug: "time",
                default: 0.30,
            },
            P {
                label: "FEEDBACK",
                slug: "feedback",
                default: 0.40,
            },
            P {
                label: "MIX",
                slug: "mix",
                default: 0.30,
            },
            P {
                label: "TYPE",
                slug: "type",
                default: 0.00,
            },
        ];
        const REVERB: &[P] = &[
            P {
                label: "ROOM",
                slug: "room",
                default: 0.55,
            },
            P {
                label: "DAMP",
                slug: "damp",
                default: 0.40,
            },
            P {
                label: "MIX",
                slug: "mix",
                default: 0.25,
            },
        ];
        match self {
            Self::NoiseGate => NG,
            Self::Wah => WAH,
            Self::Compressor => CMP,
            Self::Fuzz => FZ,
            Self::TubeScreamer => TS,
            Self::CleanBoost => BOOST,
            Self::Phaser => PHASER,
            Self::Flanger => FLANGER,
            Self::Chorus => CHORUS,
            Self::Rotary => ROTARY,
            Self::Delay => DELAY,
            Self::Reverb => REVERB,
        }
    }

    pub fn default_params(self) -> [f32; MAX_PEDAL_PARAMS] {
        let mut out = [0.0; MAX_PEDAL_PARAMS];
        for (i, spec) in self.params().iter().enumerate() {
            out[i] = spec.default;
        }
        out
    }
}

/// A position in the signal chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageId {
    Pedal(PedalId),
    Amp,
    Cab,
}

impl StageId {
    pub fn name(self) -> &'static str {
        match self {
            Self::Pedal(id) => id.name(),
            Self::Amp => "AMP",
            Self::Cab => "CAB",
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            Self::Pedal(id) => id.short_name(),
            Self::Amp => "AMP",
            Self::Cab => "CAB",
        }
    }
}

/// A track identifier (opaque, stable for the life of a session).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TrackId(pub u64);

impl TrackId {
    pub const fn new(v: u64) -> Self {
        Self(v)
    }
}

/// Monotonic generation counter guarding deferred updates (take results, IR swaps).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Generation(pub u64);

impl Generation {
    pub const fn new(v: u64) -> Self {
        Self(v)
    }

    /// Advance the counter and return the new generation.
    pub fn bump(&mut self) -> Self {
        self.0 = self.0.wrapping_add(1);
        *self
    }
}
