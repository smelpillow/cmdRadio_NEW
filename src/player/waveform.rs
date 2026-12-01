use std::sync::{Arc, Mutex};
use std::time::Duration;

use rodio::Source;

const FFT_SIZE: usize = 1024;
const WAVEFORM_WIDTH: usize = 48;
pub const SPECTRUM_BANDS: usize = 32;
const MIN_FREQUENCY_HZ: f32 = 30.0;
const MAX_FREQUENCY_HZ: f32 = 20_000.0;
const FLOOR_DB: f32 = -72.0;
const ATTACK: f32 = 0.65;
const RELEASE: f32 = 0.18;

type Complex = (f32, f32);

pub type WaveformHandle = Arc<Mutex<WaveformState>>;

#[derive(Debug)]
pub struct WaveformState {
    bars: [f32; WAVEFORM_WIDTH],
    next_bar: usize,
    spectrum: [f32; SPECTRUM_BANDS],
}

impl WaveformState {
    pub fn new() -> Self {
        Self {
            bars: [0.0; WAVEFORM_WIDTH],
            next_bar: 0,
            spectrum: [0.0; SPECTRUM_BANDS],
        }
    }

    pub fn spectrum(&self) -> [f32; SPECTRUM_BANDS] {
        self.spectrum
    }

    pub fn levels(&self) -> (f32, f32) {
        let last = if self.next_bar == 0 {
            self.bars.len() - 1
        } else {
            self.next_bar - 1
        };
        let peak = self.bars[last].clamp(0.0, 1.0);
        let average =
            (self.bars.iter().copied().sum::<f32>() / self.bars.len() as f32).clamp(0.0, 1.0);
        (peak, average)
    }

    fn push_peak(&mut self, peak: f32) {
        self.bars[self.next_bar] = peak.clamp(0.0, 1.0);
        self.next_bar = (self.next_bar + 1) % self.bars.len();
    }

    fn update_spectrum(&mut self, samples: &[f32], sample_rate: u32) {
        let magnitudes = fft_magnitudes(samples);
        for (index, level) in spectrum_bands(&magnitudes, sample_rate)
            .into_iter()
            .enumerate()
        {
            let previous = self.spectrum[index];
            let smoothing = if level > previous { ATTACK } else { RELEASE };
            self.spectrum[index] = (previous + (level - previous) * smoothing).clamp(0.0, 1.0);
        }
    }
}

pub struct WaveformSource<S> {
    inner: S,
    waveform: WaveformHandle,
    channels: u16,
    channel_sample_index: u16,
    mono_frame: f32,
    frames_per_bar: usize,
    frames_in_bar: usize,
    bar_peak: f32,
    samples: Vec<f32>,
}

impl<S> WaveformSource<S>
where
    S: Source<Item = f32>,
{
    pub fn new(inner: S, waveform: WaveformHandle) -> Self {
        let channels = inner.channels().max(1);
        let frames_per_bar = (inner.sample_rate() as usize / WAVEFORM_WIDTH).max(1);

        Self {
            inner,
            waveform,
            channels,
            channel_sample_index: 0,
            mono_frame: 0.0,
            frames_per_bar,
            frames_in_bar: 0,
            bar_peak: 0.0,
            samples: Vec::with_capacity(FFT_SIZE),
        }
    }

    fn commit_spectrum(&mut self, sample_rate: u32) {
        if let Ok(mut guard) = self.waveform.lock() {
            guard.update_spectrum(&self.samples, sample_rate);
        }
        self.samples.clear();
    }

    fn commit_peak(&mut self) {
        if let Ok(mut guard) = self.waveform.lock() {
            guard.push_peak(self.bar_peak);
        }
        self.bar_peak = 0.0;
    }
}

impl<S> Iterator for WaveformSource<S>
where
    S: Source<Item = f32>,
{
    type Item = f32;

    fn next(&mut self) -> Option<Self::Item> {
        let sample = self.inner.next()?;
        self.mono_frame += sample;
        self.channel_sample_index += 1;

        if self.channel_sample_index >= self.channels {
            self.channel_sample_index = 0;
            let mono = self.mono_frame / self.channels as f32;
            self.samples.push(mono);
            self.bar_peak = self.bar_peak.max(mono.abs().clamp(0.0, 1.0));
            self.mono_frame = 0.0;
            self.frames_in_bar += 1;

            if self.frames_in_bar >= self.frames_per_bar {
                self.frames_in_bar = 0;
                self.commit_peak();
            }

            if self.samples.len() == FFT_SIZE {
                self.commit_spectrum(self.sample_rate());
            }
        }

        Some(sample)
    }
}

impl<S> Source for WaveformSource<S>
where
    S: Source<Item = f32>,
{
    fn current_frame_len(&self) -> Option<usize> {
        self.inner.current_frame_len()
    }

    fn channels(&self) -> u16 {
        self.inner.channels()
    }

    fn sample_rate(&self) -> u32 {
        self.inner.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }
}

fn fft_magnitudes(samples: &[f32]) -> Vec<f32> {
    debug_assert!(samples.len().is_power_of_two());
    let mut values: Vec<Complex> = samples
        .iter()
        .enumerate()
        .map(|(index, sample)| {
            let angle = std::f32::consts::TAU * index as f32 / samples.len() as f32;
            let window = 0.5 * (1.0 - angle.cos());
            (sample * window, 0.0)
        })
        .collect();

    fft(&mut values);
    values[..samples.len() / 2 + 1]
        .iter()
        .map(|(real, imaginary)| (real * real + imaginary * imaginary).sqrt())
        .collect()
}

fn fft(values: &mut [Complex]) {
    let bits = values.len().trailing_zeros();
    for index in 1..values.len() {
        let reversed = index.reverse_bits() >> (usize::BITS - bits);
        if index < reversed {
            values.swap(index, reversed);
        }
    }

    let mut size = 2;
    while size <= values.len() {
        let angle = -std::f32::consts::TAU / size as f32;
        let step = (angle.cos(), angle.sin());
        for start in (0..values.len()).step_by(size) {
            let mut twiddle = (1.0, 0.0);
            for offset in 0..size / 2 {
                let even = values[start + offset];
                let odd = complex_mul(values[start + offset + size / 2], twiddle);
                values[start + offset] = (even.0 + odd.0, even.1 + odd.1);
                values[start + offset + size / 2] = (even.0 - odd.0, even.1 - odd.1);
                twiddle = complex_mul(twiddle, step);
            }
        }
        size *= 2;
    }
}

fn complex_mul(left: Complex, right: Complex) -> Complex {
    (
        left.0 * right.0 - left.1 * right.1,
        left.0 * right.1 + left.1 * right.0,
    )
}

fn spectrum_bands(magnitudes: &[f32], sample_rate: u32) -> [f32; SPECTRUM_BANDS] {
    let mut bands = [0.0; SPECTRUM_BANDS];
    let nyquist = sample_rate as f32 / 2.0;
    let upper = MAX_FREQUENCY_HZ.min(nyquist);
    if upper <= MIN_FREQUENCY_HZ || magnitudes.len() < 2 {
        return bands;
    }

    let bin_hz = sample_rate as f32 / FFT_SIZE as f32;
    let ratio = upper / MIN_FREQUENCY_HZ;

    for (index, band) in bands.iter_mut().enumerate() {
        let start_hz = MIN_FREQUENCY_HZ * ratio.powf(index as f32 / SPECTRUM_BANDS as f32);
        let end_hz = MIN_FREQUENCY_HZ * ratio.powf((index + 1) as f32 / SPECTRUM_BANDS as f32);
        let start_bin = (start_hz / bin_hz).floor() as usize;
        let end_bin = ((end_hz / bin_hz).ceil() as usize).min(magnitudes.len() - 1);
        let end_bin = end_bin.max(start_bin + 1).min(magnitudes.len());

        let peak = magnitudes[start_bin.min(magnitudes.len())..end_bin]
            .iter()
            .copied()
            .fold(0.0_f32, f32::max);
        let normalized = (peak * 2.0 / FFT_SIZE as f32).max(1e-6);
        let db = 20.0 * normalized.log10();
        *band = ((db - FLOOR_DB) / -FLOOR_DB).clamp(0.0, 1.0);
    }

    bands
}

#[cfg(test)]
mod tests {
    use rodio::buffer::SamplesBuffer;

    use super::*;

    #[test]
    fn fft_detects_one_kilohertz_tone() {
        let sample_rate = 48_000.0;
        let samples: Vec<f32> = (0..FFT_SIZE)
            .map(|index| (std::f32::consts::TAU * 1000.0 * index as f32 / sample_rate).sin())
            .collect();
        let magnitudes = fft_magnitudes(&samples);
        let peak_bin = magnitudes
            .iter()
            .enumerate()
            .max_by(|(_, left), (_, right)| left.total_cmp(right))
            .map(|(index, _)| index)
            .unwrap();
        assert!((peak_bin as f32 - 1000.0 / (sample_rate / FFT_SIZE as f32)).abs() < 1.0);
    }

    #[test]
    fn silence_has_zero_spectrum() {
        let magnitudes = fft_magnitudes(&[0.0; FFT_SIZE]);
        assert_eq!(spectrum_bands(&magnitudes, 48_000), [0.0; SPECTRUM_BANDS]);
    }

    #[test]
    fn spectrum_levels_are_bounded() {
        let samples = [1.0; FFT_SIZE];
        assert!(
            spectrum_bands(&fft_magnitudes(&samples), 48_000)
                .iter()
                .all(|level| (0.0..=1.0).contains(level))
        );
    }

    #[test]
    fn source_updates_spectrum_without_changing_audio() {
        let samples: Vec<f32> = (0..FFT_SIZE)
            .map(|index| (std::f32::consts::TAU * 1000.0 * index as f32 / 48_000.0).sin())
            .collect();
        let input = samples.clone();
        let state = Arc::new(Mutex::new(WaveformState::new()));
        let mut source = WaveformSource::new(SamplesBuffer::new(1, 48_000, input), state.clone());
        let output: Vec<f32> = source.by_ref().collect();

        assert_eq!(output, samples);
        let spectrum = state.lock().unwrap().spectrum();
        let peak_band = spectrum
            .iter()
            .enumerate()
            .max_by(|(_, left), (_, right)| left.total_cmp(right))
            .map(|(index, _)| index)
            .unwrap();
        let band_frequency =
            30.0 * (20_000.0_f32 / 30.0).powf((peak_band as f32 + 0.5) / SPECTRUM_BANDS as f32);
        assert!((band_frequency - 1000.0).abs() < 150.0);
    }
}
