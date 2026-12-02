use std::f32::consts::TAU;
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::PSTR;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Media::Audio::{
    waveOutClose, waveOutOpen, waveOutPrepareHeader, waveOutReset, waveOutUnprepareHeader,
    waveOutWrite, CALLBACK_EVENT, HWAVEOUT, WAVEFORMATEX, WAVEHDR, WAVE_FORMAT_PCM, WAVE_MAPPER,
    WHDR_DONE,
};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

const SAMPLE_RATE: usize = 44_100;
const NUM_BUFFERS: usize = 4;
const BUFFER_SAMPLES: usize = 256; // ~5.8 ms per buffer
const MAX_VOICES: usize = 8;
const TICK_DEBOUNCE: Duration = Duration::from_millis(35);
const IDLE_SILENT_BUFFERS: usize = 310; // ~1.8s silence before releasing audio device

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundKind {
    Open,
    Tick,
    Tab,
}

pub struct SoundBank {
    enabled: bool,
    volume: f32,
}

impl SoundBank {
    pub fn new(enabled: bool, volume: f32) -> Self {
        Self {
            enabled,
            volume: volume.clamp(0.0, 1.0),
        }
    }

    pub fn rebuild(&mut self, enabled: bool, volume: f32) {
        self.enabled = enabled;
        self.volume = volume.clamp(0.0, 1.0);
    }

    pub fn play(&self, kind: SoundKind) {
        if !self.enabled || self.volume <= 0.01 {
            return;
        }
        engine().enqueue(kind, self.volume);
    }
}

pub fn play_preview_tick(volume: f32) {
    let vol = volume.clamp(0.0, 1.0);
    if vol <= 0.01 {
        return;
    }
    engine().enqueue(SoundKind::Tick, vol);
}

#[derive(Clone, Copy)]
struct QueuedVoice {
    kind: SoundKind,
    gain: f32,
}

struct ActiveVoice {
    kind: SoundKind,
    pos: usize,
    gain: f32,
}

struct SharedQueue {
    pending: Vec<QueuedVoice>,
    last_tick: Option<Instant>,
}

struct AudioEngine {
    queue: Mutex<SharedQueue>,
    cv: Condvar,
}

static ENGINE: OnceLock<AudioEngine> = OnceLock::new();

fn engine() -> &'static AudioEngine {
    ENGINE.get_or_init(|| {
        let eng = AudioEngine {
            queue: Mutex::new(SharedQueue {
                pending: Vec::with_capacity(MAX_VOICES),
                last_tick: None,
            }),
            cv: Condvar::new(),
        };
        std::thread::Builder::new()
            .name("radial-audio-mixer".into())
            .spawn(|| audio_thread_main())
            .ok();
        eng
    })
}

impl AudioEngine {
    fn enqueue(&self, kind: SoundKind, gain: f32) {
        let Ok(mut q) = self.queue.lock() else {
            return;
        };
        if kind == SoundKind::Tick {
            let now = Instant::now();
            if let Some(prev) = q.last_tick {
                if now.duration_since(prev) < TICK_DEBOUNCE {
                    return;
                }
            }
            q.last_tick = Some(now);
        }
        if q.pending.len() >= MAX_VOICES {
            q.pending.remove(0);
        }
        q.pending.push(QueuedVoice { kind, gain });
        self.cv.notify_one();
    }
}

struct SampleBank {
    open: Vec<f32>,
    tick: Vec<f32>,
    tab: Vec<f32>,
}

impl SampleBank {
    fn new() -> Self {
        Self {
            open: synth_open(),
            tick: synth_tick(),
            tab: synth_tab(),
        }
    }

    fn samples(&self, kind: SoundKind) -> &[f32] {
        match kind {
            SoundKind::Open => &self.open,
            SoundKind::Tick => &self.tick,
            SoundKind::Tab => &self.tab,
        }
    }
}

fn mix_into_buffer(
    out: &mut [i16; BUFFER_SAMPLES],
    voices: &mut Vec<ActiveVoice>,
    bank: &SampleBank,
) -> bool {
    let mut had_audio = false;
    for sample_out in out.iter_mut() {
        let mut acc = 0.0f32;
        for v in voices.iter_mut() {
            let data = bank.samples(v.kind);
            if v.pos < data.len() {
                acc += data[v.pos] * v.gain;
                v.pos += 1;
                had_audio = true;
            }
        }
        let clamped = acc.clamp(-0.95, 0.95);
        *sample_out = (clamped * 32767.0) as i16;
    }
    voices.retain(|v| v.pos < bank.samples(v.kind).len());
    had_audio
}

fn audio_thread_main() {
    let bank = SampleBank::new();
    let eng = engine();

    loop {
        // Sleep completely (0% CPU, no open audio handle) until a sound is requested
        let initial_voices: Vec<QueuedVoice> = {
            let Ok(mut q) = eng.queue.lock() else {
                return;
            };
            while q.pending.is_empty() {
                q = match eng.cv.wait(q) {
                    Ok(guard) => guard,
                    Err(_) => return,
                };
            }
            std::mem::take(&mut q.pending)
        };

        run_active_stream(eng, &bank, initial_voices);
    }
}

fn run_active_stream(
    eng: &AudioEngine,
    bank: &SampleBank,
    initial_voices: Vec<QueuedVoice>,
) {
    unsafe {
        let Ok(event) = CreateEventW(None, false, false, None) else {
            return;
        };

        let wfx = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: SAMPLE_RATE as u32,
            nAvgBytesPerSec: (SAMPLE_RATE * 2) as u32,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };

        let mut hwo = HWAVEOUT::default();
        let res = waveOutOpen(
            Some(&mut hwo),
            WAVE_MAPPER,
            &wfx,
            event.0 as usize,
            0,
            CALLBACK_EVENT,
        );
        if res != 0 || hwo.is_invalid() {
            let _ = CloseHandle(event);
            return;
        }

        // Pinned heap allocations so WinMM DMA/async buffers never move
        let mut buffers = Box::new([[0i16; BUFFER_SAMPLES]; NUM_BUFFERS]);
        let mut headers = Box::new([WAVEHDR::default(); NUM_BUFFERS]);
        let hdr_size = std::mem::size_of::<WAVEHDR>() as u32;

        for i in 0..NUM_BUFFERS {
            headers[i].lpData = PSTR(buffers[i].as_mut_ptr() as *mut u8);
            headers[i].dwBufferLength = (BUFFER_SAMPLES * 2) as u32;
            if waveOutPrepareHeader(hwo, &mut headers[i], hdr_size) != 0 {
                let _ = waveOutReset(hwo);
                for j in 0..i {
                    let _ = waveOutUnprepareHeader(hwo, &mut headers[j], hdr_size);
                }
                let _ = waveOutClose(hwo);
                let _ = CloseHandle(event);
                return;
            }
        }

        let mut voices: Vec<ActiveVoice> = Vec::with_capacity(MAX_VOICES);
        for qv in initial_voices {
            voices.push(ActiveVoice {
                kind: qv.kind,
                pos: 0,
                gain: qv.gain,
            });
        }

        // Submit buffer 0 as a 5.8ms silent warm-up so WASAPI never clips/fades the first sound
        buffers[0].fill(0);
        let _ = waveOutWrite(hwo, &mut headers[0], hdr_size);

        // Prime remaining buffers with active voices
        for i in 1..NUM_BUFFERS {
            mix_into_buffer(&mut buffers[i], &mut voices, bank);
            let _ = waveOutWrite(hwo, &mut headers[i], hdr_size);
        }

        let mut silent_buffers = 0usize;

        loop {
            let _ = WaitForSingleObject(event, 20);

            // Drain any newly queued sounds
            if let Ok(mut q) = eng.queue.lock() {
                if !q.pending.is_empty() {
                    for qv in q.pending.drain(..) {
                        if voices.len() >= MAX_VOICES {
                            voices.remove(0);
                        }
                        voices.push(ActiveVoice {
                            kind: qv.kind,
                            pos: 0,
                            gain: qv.gain,
                        });
                    }
                    silent_buffers = 0;
                }
            }

            for i in 0..NUM_BUFFERS {
                if (headers[i].dwFlags & WHDR_DONE) != 0 {
                    let had_audio = mix_into_buffer(&mut buffers[i], &mut voices, bank);
                    if had_audio || !voices.is_empty() {
                        silent_buffers = 0;
                    } else {
                        silent_buffers += 1;
                    }
                    let _ = waveOutWrite(hwo, &mut headers[i], hdr_size);
                }
            }

            if voices.is_empty() && silent_buffers >= IDLE_SILENT_BUFFERS {
                break;
            }
        }

        let _ = waveOutReset(hwo);
        for i in 0..NUM_BUFFERS {
            let _ = waveOutUnprepareHeader(hwo, &mut headers[i], hdr_size);
        }
        let _ = waveOutClose(hwo);
        let _ = CloseHandle(event);
    }
}

fn synth_open() -> Vec<f32> {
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
    samples
}

fn synth_tick() -> Vec<f32> {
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
    samples
}

fn synth_tab() -> Vec<f32> {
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
    samples
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waveforms_are_finite_and_normalized() {
        for (name, buf) in [
            ("open", synth_open()),
            ("tick", synth_tick()),
            ("tab", synth_tab()),
        ] {
            assert!(!buf.is_empty(), "{name} waveform should not be empty");
            for &s in &buf {
                assert!(s.is_finite(), "{name} has non-finite sample");
                assert!(s.abs() <= 1.0, "{name} sample out of range: {s}");
            }
        }
    }

    #[test]
    fn rapid_sound_bank_playback_does_not_block_or_panic() {
        let mut bank = SoundBank::new(true, 0.45);
        bank.play(SoundKind::Open);
        for _ in 0..30 {
            bank.play(SoundKind::Tick);
        }
        bank.rebuild(true, 0.70);
        bank.play(SoundKind::Tab);
        play_preview_tick(0.5);
    }
}
