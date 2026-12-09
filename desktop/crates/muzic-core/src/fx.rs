//! Equalizer and effects (#66), like Riff's audio engine: 10-band EQ, normalization, crossfade,
//! speed, pitch, reverb, echo, distortion and mono. Saved per device. The desktop plays them
//! through mpv's audio filters (`af`); the web player has the same settings in `web/fx.js`.

use serde::{Deserialize, Serialize};

/// Store key of [`AudioFx`].
pub const KEY: &str = "audioFx";

/// Band centers in Hz (as in Riff).
pub const BANDS: [u32; 10] = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
pub const EQ_MAX: f32 = 12.0;

/// Built-in presets: name and gains in dB.
pub const PRESETS: &[(&str, [f32; 10])] = &[
    ("Flat", [0.0; 10]),
    ("Bass boost", [6.0, 5.0, 4.0, 2.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("Treble boost", [0.0, 0.0, 0.0, 0.0, 0.0, 0.5, 2.0, 4.0, 5.0, 6.0]),
    ("Vocal", [-2.0, -2.0, -1.0, 1.0, 3.0, 4.0, 3.5, 2.0, 0.0, -1.0]),
    ("Speech", [-6.0, -4.0, -1.0, 2.0, 4.0, 4.0, 3.0, 1.0, -2.0, -4.0]),
    ("Rock", [4.5, 3.5, 2.0, 0.5, -1.0, -0.5, 1.0, 2.5, 3.5, 4.0]),
    ("Pop", [-1.0, 0.5, 2.0, 3.5, 3.5, 2.0, 0.5, -0.5, -1.0, -1.0]),
    ("Electronic", [4.5, 4.0, 1.5, 0.0, -1.5, 1.5, 0.5, 1.5, 4.0, 4.5]),
    ("Classical", [4.0, 3.0, 2.0, 1.5, -1.0, -1.0, 0.0, 2.0, 3.0, 3.5]),
    ("Jazz", [3.0, 2.0, 1.0, 2.0, -1.5, -1.5, 0.0, 1.5, 2.5, 3.0]),
    ("Hip-hop", [5.0, 4.5, 1.5, 3.0, -1.0, -1.0, 1.5, -0.5, 1.5, 3.0]),
    ("Loudness", [5.0, 3.5, 0.0, 0.0, -2.0, 0.0, -1.0, -3.0, 4.0, 1.0]),
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioFx {
    pub eq: [f32; 10],
    /// Name of the chosen preset ("" = changed by hand)
    pub preset: String,
    /// Own presets
    pub custom: Vec<(String, [f32; 10])>,
    pub normalize: bool,
    /// Seconds, 0 = off
    pub crossfade: f32,
    /// Tempo, pitch kept (0.5–2)
    pub speed: f32,
    /// Semitones (−12…12)
    pub pitch: f32,
    /// 0–100
    pub reverb: f32,
    pub echo: f32,
    pub distortion: f32,
    pub mono: bool,
}

impl Default for AudioFx {
    fn default() -> Self {
        AudioFx { eq: [0.0; 10], preset: "Flat".into(), custom: Vec::new(), normalize: false, crossfade: 0.0, speed: 1.0, pitch: 0.0, reverb: 0.0, echo: 0.0, distortion: 0.0, mono: false }
    }
}

impl AudioFx {
    /// An effect that changes the song itself is on (tempo, pitch, reverb, echo, distortion).
    /// Equalizer, normalizing, mono and crossfade don't count: they are meant to stay on.
    pub fn marked(&self) -> bool {
        self.speed != 1.0 || self.pitch != 0.0 || self.reverb > 0.0 || self.echo > 0.0 || self.distortion > 0.0
    }

    /// mpv `af` value: one lavfi graph, empty when nothing is on.
    pub fn mpv_af(&self) -> String {
        let mut f: Vec<String> = Vec::new();
        if self.mono {
            f.push("pan=stereo|c0=0.5*c0+0.5*c1|c1=0.5*c0+0.5*c1".into());
        }
        for (hz, g) in BANDS.iter().zip(self.eq) {
            if g.abs() >= 0.05 {
                f.push(format!("equalizer=f={hz}:t=q:w=1.1:g={:.1}", g.clamp(-EQ_MAX, EQ_MAX)));
            }
        }
        if self.distortion > 0.0 {
            // Drive into a soft clipper, then back down (like Riff's wave shaper)
            let d = self.distortion.clamp(0.0, 100.0);
            f.push(format!("volume={:.1}dB,asoftclip=type=atan,volume={:.1}dB", d * 0.3, -d * 0.15));
        }
        if self.echo > 0.0 {
            // Riff: delay 300 ms, feedback 0.35
            f.push(format!("aecho=1:1:300|600|900:{:.2}|{:.2}|{:.2}", self.echo / 100.0 * 0.6, self.echo / 100.0 * 0.21, self.echo / 100.0 * 0.07));
        }
        if self.reverb > 0.0 {
            // Several short reflections in place of Riff's impulse response
            let r = self.reverb / 100.0;
            f.push(format!("aecho=1:1:23|37|53|79|113:{:.2}|{:.2}|{:.2}|{:.2}|{:.2}", r * 0.5, r * 0.4, r * 0.32, r * 0.25, r * 0.18));
        }
        if self.pitch.abs() >= 0.05 {
            // Pitch without changing tempo: play faster/slower, then stretch back
            let k = 2f32.powf(self.pitch.clamp(-12.0, 12.0) / 12.0);
            f.push(format!("aresample=48000,asetrate={:.0},aresample=48000,atempo={:.4}", 48000.0 * k, 1.0 / k));
        }
        if self.normalize {
            f.push("dynaudnorm=f=250:g=15:p=0.9".into());
        }
        if f.is_empty() { String::new() } else { format!("lavfi=[{}]", f.join(",")) }
    }

    /// mpv `speed` (tempo with pitch kept by scaletempo).
    pub fn mpv_speed(&self) -> f64 {
        self.speed.clamp(0.5, 2.0) as f64
    }

    /// All presets, built-in and own.
    pub fn presets(&self) -> Vec<(String, [f32; 10])> {
        PRESETS.iter().map(|(n, g)| (n.to_string(), *g)).chain(self.custom.iter().cloned()).collect()
    }

    pub fn apply_preset(&mut self, name: &str) {
        if let Some((_, g)) = self.presets().into_iter().find(|(n, _)| n == name) {
            self.eq = g;
            self.preset = name.into();
        }
    }

    /// Saves the current curve as an own preset (replaces one with the same name).
    pub fn save_preset(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() || PRESETS.iter().any(|(n, _)| *n == name) {
            return;
        }
        self.custom.retain(|(n, _)| n != name);
        self.custom.push((name.into(), self.eq));
        self.preset = name.into();
    }

    pub fn delete_preset(&mut self, name: &str) {
        self.custom.retain(|(n, _)| n != name);
        if self.preset == name {
            self.preset.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters() {
        assert_eq!(AudioFx::default().mpv_af(), "");
        let mut fx = AudioFx::default();
        fx.apply_preset("Bass boost");
        fx.normalize = true;
        let af = fx.mpv_af();
        assert!(af.starts_with("lavfi=[equalizer=f=32:t=q:w=1.1:g=6.0,"), "{af}");
        assert!(af.ends_with("dynaudnorm=f=250:g=15:p=0.9]"));
        assert!(!af.contains("f=1000:"), "flat bands are left out");
        fx.pitch = 12.0;
        assert!(fx.mpv_af().contains("asetrate=96000,aresample=48000,atempo=0.5000"));
    }

    #[test]
    fn own_presets() {
        let mut fx = AudioFx::default();
        fx.eq[3] = 2.0;
        fx.save_preset("Mine");
        fx.save_preset("Flat"); // built-in names stay
        assert_eq!(fx.custom.len(), 1);
        fx.apply_preset("Flat");
        assert_eq!(fx.eq, [0.0; 10]);
        fx.apply_preset("Mine");
        assert_eq!(fx.eq[3], 2.0);
        fx.delete_preset("Mine");
        assert!(fx.custom.is_empty() && fx.preset.is_empty());
    }
    #[test]
    fn only_song_changing_effects_mark() {
        let mut fx = AudioFx { eq: [3.0; 10], normalize: true, mono: true, crossfade: 5.0, ..Default::default() };
        assert!(!fx.marked());
        fx.speed = 1.25;
        assert!(fx.marked());
    }

}
