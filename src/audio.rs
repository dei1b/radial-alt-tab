use std::f32::consts::TAU;
use windows::core::PCWSTR;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

const SAMPLE_RATE: usize = 44_100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundKind {
    Open,
    Tick,
    Tab,
    Select,
}

pub struct SoundBank {
    enabled: bool,
    volume: f32,
    wav_open: Vec<u8>,
    wav_tick: Vec<u8>,
    wav_tab: Vec<u8>,
    wav_select: Vec<u8>,
}

impl SoundBank {
    pub fn new(enabled: bool, volume: f32) -> Self {
        let vol = volume.clamp(0.0, 1.0);
        Self {
            enabled,
            volume: vol,
            wav_open: synth_open(vol),
            wav_tick: synth_tick(vol),
            wav_tab: synth_tab(vol),
            wav_select: synth_select(vol),
        }
    }

    pub fn rebuild(&mut self, enabled: bool, volume: f32) {
        let vol = volume.clamp(0.0, 1.0);
        self.enabled = enabled;
        if (self.volume - vol).abs() > 0.005 {
            unsafe {
                // Stop any async in-memory sound before replacing WAV buffers
                let _ = PlaySoundW(PCWSTR::null(), None, SND_NODEFAULT);
            }
            self.volume = vol;
            self.wav_open = synth_open(vol);
            self.wav_tick = synth_tick(vol);
            self.wav_tab = synth_tab(vol);
            self.wav_select = synth_select(vol);
        }
    }

    pub fn play(&self, kind: SoundKind) {
        if !self.enabled || self.volume <= 0.01 {
            return;
        }
        let buf = match kind {
            SoundKind::Open => &self.wav_open,
            SoundKind::Tick => &self.wav_tick,
            SoundKind::Tab => &self.wav_tab,
            SoundKind::Select => &self.wav_select,
        };
        if buf.len() <= 44 {
            return;
        }
        unsafe {
            let _ = PlaySoundW(
                PCWSTR(buf.as_ptr() as *const u16),
                None,
                SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
            );
        }
    }
}

pub fn play_preview_tick(volume: f32) {
    let bank = SoundBank::new(true, volume);
    bank.play(SoundKind::Tick);
    // Keep buffer alive long enough for 18ms async play or play synchronously?
    // Wait briefly so SND_MEMORY pointer stays valid during the 18ms sound.
    std::thread::sleep(std::time::Duration::from_millis(25));
    unsafe {
        let _ = PlaySoundW(PCWSTR::null(), None, SND_NODEFAULT);
    }
}

fn build_wav(samples: &[f32], gain: f32) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let riff_size = 36 + data_bytes;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);

    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // AudioFormat = PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // Mono
    out.extend_from_slice(&(SAMPLE_RATE as u32).to_le_bytes());
    out.extend_from_slice(&((SAMPLE_RATE * 2) as u32).to_le_bytes()); // ByteRate
    out.extend_from_slice(&2u16.to_le_bytes()); // BlockAlign
    out.extend_from_slice(&16u16.to_le_bytes()); // BitsPerSample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());

    for &s in samples {
        let v = (s * gain).clamp(-0.98, 0.98);
        let pcm = (v * 32767.0) as i16;
        out.extend_from_slice(&pcm.to_le_bytes());
    }
    out
}

fn synth_open(volume: f32) -> Vec<u8> {
    let n = (SAMPLE_RATE * 48) / 1000;
    let mut samples = Vec::with_capacity(n);
    let mut phase = 0.0f32;
    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE as f32;
        let u = i as f32 / n as f32;
        let freq = 145.0 + (82.0 - 145.0) * u;
        phase += TAU * freq / SAMPLE_RATE as f32;
        let fade_in = (t / 0.003).min(1.0);
        let env = fade_in * (-t * 58.0).exp() * (1.0 - u * 0.2);
        let sig = phase.sin() * 0.8 + (phase * 2.0).sin() * 0.2;
        samples.push(sig * env * 0.45);
    }
    build_wav(&samples, volume)
}

fn synth_tick(volume: f32) -> Vec<u8> {
    let n = (SAMPLE_RATE * 18) / 1000;
    let mut samples = Vec::with_capacity(n);
    let mut phase_hi = 0.0f32;
    let mut phase_lo = 0.0f32;
    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE as f32;
        let u = i as f32 / n as f32;
        let freq_hi = 760.0 + (290.0 - 760.0) * u;
        phase_hi += TAU * freq_hi / SAMPLE_RATE as f32;
        phase_lo += TAU * 170.0 / SAMPLE_RATE as f32;
        let fade_in = (t / 0.001).min(1.0);
        let env_hi = fade_in * (-t * 195.0).exp();
        let env_lo = fade_in * (-t * 130.0).exp();
        let sig = phase_hi.sin() * env_hi * 0.65 + phase_lo.sin() * env_lo * 0.35;
        samples.push(sig * 0.38);
    }
    build_wav(&samples, volume)
}

fn synth_tab(volume: f32) -> Vec<u8> {
    let n = (SAMPLE_RATE * 22) / 1000;
    let mut samples = Vec::with_capacity(n);
    let mut phase = 0.0f32;
    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE as f32;
        let u = i as f32 / n as f32;
        let freq = 560.0 + (840.0 - 560.0) * u;
        phase += TAU * freq / SAMPLE_RATE as f32;
        let fade_in = (t / 0.0015).min(1.0);
        let env = fade_in * (-t * 145.0).exp();
        samples.push(phase.sin() * env * 0.34);
    }
    build_wav(&samples, volume)
}

fn synth_select(volume: f32) -> Vec<u8> {
    let n = (SAMPLE_RATE * 42) / 1000;
    let mut samples = Vec::with_capacity(n);
    let mut phase = 0.0f32;
    for i in 0..n {
        let t = i as f32 / SAMPLE_RATE as f32;
        let u = i as f32 / n as f32;
        let freq = 380.0 + (220.0 - 380.0) * u;
        phase += TAU * freq / SAMPLE_RATE as f32;
        let fade_in = (t / 0.002).min(1.0);
        let env = fade_in * (-t * 72.0).exp();
        let sig = phase.sin() * 0.78 + (phase * 2.0).sin() * 0.22;
        samples.push(sig * env * 0.40);
    }
    build_wav(&samples, volume)
}
