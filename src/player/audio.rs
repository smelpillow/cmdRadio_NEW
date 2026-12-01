use std::io::{BufReader, Read};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rodio::dynamic_mixer::{self, DynamicMixerController};
use rodio::{Decoder, Sink, Source};

use crate::logger;
use crate::player::stream::{
    HttpStream, IcyMetadata, IcyMetadataHandle, IcyStream, PlaybackProgressHandle, PrefixedReader,
    RadioStream,
};
use crate::player::waveform::{WaveformHandle, WaveformSource, WaveformState};

const MAX_PLS_BYTES: u64 = 64 * 1024;
const MAX_PLS_REDIRECTS: usize = 3;

pub struct RadioPlayer {
    output_stream: Option<cpal::Stream>,
    mixer: Option<Arc<DynamicMixerController<f32>>>,
    stream_error: Arc<Mutex<Option<String>>>,
    bound_output_device_name: Option<String>,
    sink: Option<Sink>,
    paused: bool,
    volume: f32,
    stream_bitrate_kbps: Option<u32>,
    stream_content_type: Option<String>,
    waveform: Option<WaveformHandle>,
    icy_metadata: Option<IcyMetadataHandle>,
    playback_progress: Option<PlaybackProgressHandle>,
}

pub struct OpenedRadioStream {
    reader: Box<dyn std::io::Read + Send + Sync + 'static>,
    icy_metaint: Option<usize>,
    bitrate_kbps: Option<u32>,
    content_type: Option<String>,
}

pub struct PreparedAudio {
    source: Box<dyn Source<Item = f32> + Send>,
    metadata: IcyMetadataHandle,
    playback_progress: PlaybackProgressHandle,
    waveform: WaveformHandle,
    bitrate_kbps: Option<u32>,
    content_type: Option<String>,
}

impl RadioPlayer {
    pub fn new() -> Result<Self, String> {
        Ok(Self {
            output_stream: None,
            mixer: None,
            stream_error: Arc::new(Mutex::new(None)),
            bound_output_device_name: None,
            sink: None,
            paused: false,
            volume: 1.0,
            stream_bitrate_kbps: None,
            stream_content_type: None,
            waveform: None,
            icy_metadata: None,
            playback_progress: None,
        })
    }

    #[allow(dead_code)]
    pub fn play_from_url(&mut self, url: &str, timeout: Duration) -> Result<(), String> {
        logger::info(&format!(
            "play_from_url requested: url={} timeout_secs={}",
            url,
            timeout.as_secs().max(1)
        ));
        let stream = Self::open_url(url, timeout)?;
        let prepared = Self::prepare_open_stream(stream)?;
        self.play_prepared(prepared)
    }

    pub fn open_url(url: &str, timeout: Duration) -> Result<OpenedRadioStream, String> {
        Self::open_url_with_depth(url, timeout, 0)
    }

    fn open_url_with_depth(
        url: &str,
        timeout: Duration,
        depth: usize,
    ) -> Result<OpenedRadioStream, String> {
        if depth > MAX_PLS_REDIRECTS {
            return Err(String::from("too many nested PLS playlists"));
        }

        let agent = ureq::AgentBuilder::new()
            .timeout_connect(timeout)
            .timeout_read(timeout)
            .timeout_write(timeout)
            .build();

        let response = agent
            .get(url)
            .set("Icy-MetaData", "1")
            .call()
            .map_err(|e| format!("http request failed: {e}"))?;

        let icy_metaint = response
            .header("icy-metaint")
            .and_then(|v| v.trim().parse::<usize>().ok());
        let bitrate_kbps = response
            .header("icy-br")
            .and_then(|v| v.trim().parse::<u32>().ok());
        let content_type = response
            .header("content-type")
            .map(|v| v.trim().to_string());
        let mut reader = response.into_reader();
        let mut prefix = [0_u8; 10];
        match reader.read_exact(&mut prefix) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::UnexpectedEof => {
                return Err(format_stream_probe_error(
                    content_type.as_deref(),
                    &prefix,
                    "No audio data received from the server",
                ));
            }
            Err(err) => return Err(format!("stream probe failed: {err}")),
        }

        if is_pls_response(content_type.as_deref(), &prefix) {
            let mut body = prefix.to_vec();
            reader
                .take(MAX_PLS_BYTES.saturating_sub(body.len() as u64))
                .read_to_end(&mut body)
                .map_err(|e| format!("failed to read PLS playlist: {e}"))?;

            let stream_url = parse_pls_entries(&body)
                .into_iter()
                .next()
                .ok_or_else(|| String::from("PLS playlist contains no HTTP stream"))?;
            return Self::open_url_with_depth(&stream_url, timeout, depth + 1);
        }

        if let Some(problem) = classify_non_audio_response(content_type.as_deref(), &prefix) {
            return Err(problem);
        }

        Ok(OpenedRadioStream {
            icy_metaint,
            bitrate_kbps,
            content_type,
            reader: Box::new(PrefixedReader::new(prefix.to_vec(), reader)),
        })
    }

    pub fn prepare_open_stream(opened_stream: OpenedRadioStream) -> Result<PreparedAudio, String> {
        let metadata_handle = Arc::new(Mutex::new(None));
        let playback_progress = Arc::new(AtomicU64::new(current_epoch_secs()));

        let stream = if let Some(metaint) = opened_stream.icy_metaint.filter(|v| *v > 0) {
            RadioStream::Icy(IcyStream::new(
                opened_stream.reader,
                metaint,
                Arc::clone(&metadata_handle),
                Some(Arc::clone(&playback_progress)),
            ))
        } else {
            RadioStream::Http(HttpStream::new(
                opened_stream.reader,
                Some(Arc::clone(&playback_progress)),
            ))
        };

        let decoder = Decoder::new(BufReader::new(stream)).map_err(|e| {
            format_stream_decoder_error(
                opened_stream.content_type.as_deref(),
                &format!("decoder error. stream may require unsupported codec: {e}"),
            )
        })?;

        let waveform = Arc::new(Mutex::new(WaveformState::new()));
        let waveform_source =
            WaveformSource::new(decoder.convert_samples::<f32>(), Arc::clone(&waveform));

        Ok(PreparedAudio {
            source: Box::new(waveform_source),
            metadata: metadata_handle,
            playback_progress,
            waveform,
            bitrate_kbps: opened_stream.bitrate_kbps,
            content_type: opened_stream.content_type,
        })
    }

    pub fn play_prepared(&mut self, prepared: PreparedAudio) -> Result<(), String> {
        self.stop();
        self.ensure_output()?;

        self.stream_bitrate_kbps = prepared.bitrate_kbps;
        self.stream_content_type = prepared.content_type;

        let mixer = self
            .mixer
            .as_ref()
            .ok_or_else(|| String::from("audio mixer not available"))?;

        let (sink, queue_output) = Sink::new_idle();
        mixer.add(queue_output);
        sink.set_volume(self.volume);
        sink.append(prepared.source);
        sink.play();

        self.sink = Some(sink);
        self.paused = false;
        self.icy_metadata = Some(prepared.metadata);
        self.playback_progress = Some(prepared.playback_progress);
        self.waveform = Some(prepared.waveform);
        Ok(())
    }

    pub fn toggle_pause(&mut self) -> Result<bool, String> {
        let sink = self
            .sink
            .as_ref()
            .ok_or_else(|| String::from("nothing is playing"))?;

        if self.paused {
            sink.play();
            self.paused = false;
        } else {
            sink.pause();
            self.paused = true;
        }
        Ok(self.paused)
    }

    pub fn stop(&mut self) {
        if let Some(sink) = self.sink.take() {
            sink.stop();
        }
        logger::info("playback stopped");
        self.paused = false;
        self.icy_metadata = None;
        self.playback_progress = None;
        self.stream_bitrate_kbps = None;
        self.stream_content_type = None;
        self.waveform = None;
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn has_active_stream(&self) -> bool {
        self.sink.is_some()
    }

    pub fn is_stream_ended(&self) -> bool {
        self.sink.as_ref().map(|sink| sink.empty()).unwrap_or(false)
    }

    pub fn last_audio_progress_epoch_secs(&self) -> Option<u64> {
        self.playback_progress
            .as_ref()
            .map(|p| p.load(Ordering::Relaxed))
    }

    pub fn volume(&self) -> f32 {
        self.volume
    }

    pub fn adjust_volume(&mut self, delta: f32) -> f32 {
        self.volume = (self.volume + delta).clamp(0.0, 1.0);
        if let Some(sink) = &self.sink {
            sink.set_volume(self.volume);
        }
        self.volume
    }

    pub fn set_volume(&mut self, volume: f32) -> f32 {
        self.volume = volume.clamp(0.0, 1.0);
        if let Some(sink) = &self.sink {
            sink.set_volume(self.volume);
        }
        self.volume
    }

    pub fn default_output_device_changed(&self) -> bool {
        let Some(bound_name) = self.bound_output_device_name.as_ref() else {
            return false;
        };

        let Some(current_name) = current_default_output_device_name() else {
            return false;
        };

        current_name != *bound_name
    }

    /// Returns the last error reported by the audio backend, if any.
    pub fn take_stream_error(&self) -> Option<String> {
        self.stream_error.lock().ok()?.take()
    }

    pub fn invalidate_output_device(&mut self) {
        if let Some(sink) = self.sink.take() {
            sink.stop();
        }
        logger::warn("invalidating audio output device and sink for rebind");
        self.output_stream = None;
        self.mixer = None;
        self.bound_output_device_name = None;
        self.paused = false;
    }

    pub fn stream_bitrate_kbps(&self) -> Option<u32> {
        self.stream_bitrate_kbps
    }

    pub fn stream_content_type(&self) -> Option<&str> {
        self.stream_content_type.as_deref()
    }

    pub fn spectrum_levels(&self) -> [f32; crate::player::waveform::SPECTRUM_BANDS] {
        self.waveform
            .as_ref()
            .and_then(|handle| handle.try_lock().ok().map(|state| state.spectrum()))
            .unwrap_or([0.0; crate::player::waveform::SPECTRUM_BANDS])
    }

    pub fn waveform_levels(&self) -> (f32, f32) {
        self.waveform
            .as_ref()
            .and_then(|handle| handle.try_lock().ok().map(|state| state.levels()))
            .unwrap_or((0.0, 0.0))
    }

    pub fn current_metadata(&self) -> Option<IcyMetadata> {
        let handle = self.icy_metadata.as_ref()?;
        let guard = handle.try_lock().ok()?;
        guard.clone()
    }

    fn ensure_output(&mut self) -> Result<(), String> {
        let current_default_name = current_default_output_device_name();
        let has_output = self.output_stream.is_some() && self.mixer.is_some();
        let device_changed = match (
            self.bound_output_device_name.as_deref(),
            current_default_name.as_deref(),
        ) {
            (Some(bound), Some(current)) => bound != current,
            _ => false,
        };

        if !has_output || device_changed {
            if device_changed {
                logger::warn("default output device change detected in ensure_output");
            }
            self.output_stream = None;
            self.mixer = None;
            let (stream, mixer) = open_default_output(Arc::clone(&self.stream_error))
                .map_err(|e| format!("audio output init failed: {e}"))?;
            self.output_stream = Some(stream);
            self.mixer = Some(mixer);
            self.bound_output_device_name = current_default_output_device_name();
            if let Some(name) = self.bound_output_device_name.as_deref() {
                logger::info(&format!("audio output bound to default device: {}", name));
            } else {
                logger::warn("audio output bound, but default device name unavailable");
            }
        }
        Ok(())
    }
}

fn format_stream_probe_error(content_type: Option<&str>, prefix: &[u8], fallback: &str) -> String {
    if let Some(problem) = classify_non_audio_response(content_type, prefix) {
        return problem;
    }

    if prefix.is_empty() {
        return String::from(fallback);
    }

    String::from(fallback)
}

fn format_stream_decoder_error(content_type: Option<&str>, fallback: &str) -> String {
    if let Some(problem) = classify_non_audio_response(content_type, &[]) {
        return problem;
    }

    String::from(fallback)
}

fn classify_non_audio_response(content_type: Option<&str>, prefix: &[u8]) -> Option<String> {
    let media_type = content_type
        .map(|value| value.split(';').next().unwrap_or(value).trim())
        .filter(|value| !value.is_empty());

    if let Some(media_type) = media_type {
        let normalized = media_type.to_ascii_lowercase();
        if matches!(
            normalized.as_str(),
            "text/html" | "application/xhtml+xml" | "text/plain"
        ) {
            return Some(format!(
                "The station URL is not a radio stream: server returned {media_type} instead of audio"
            ));
        }

        if !normalized.starts_with("audio/")
            && !matches!(
                normalized.as_str(),
                "application/ogg" | "application/octet-stream"
            )
        {
            return Some(format!(
                "The station responded with an unsupported content type: {media_type}"
            ));
        }
    }

    let html_prefix = String::from_utf8_lossy(prefix);
    let html_prefix = html_prefix.trim_start_matches('\u{feff}').trim_start();
    let normalized_prefix = html_prefix.to_ascii_lowercase();

    if normalized_prefix.contains("<html") || normalized_prefix.contains("<!doctype html") {
        return Some(String::from(
            "The station URL is not a radio stream: the server returned HTML instead of audio",
        ));
    }

    None
}

fn is_pls_response(content_type: Option<&str>, prefix: &[u8]) -> bool {
    let content_type_matches = content_type
        .map(|value| {
            let media_type = value.split(';').next().unwrap_or(value).trim();
            matches!(
                media_type.to_ascii_lowercase().as_str(),
                "audio/x-scpls" | "audio/scpls" | "application/pls"
            )
        })
        .unwrap_or(false);

    content_type_matches
        || String::from_utf8_lossy(prefix)
            .trim_start_matches('\u{feff}')
            .trim_start()
            .to_ascii_lowercase()
            .starts_with("[playlist]")
}

fn parse_pls_entries(body: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(body);
    let mut entries = text
        .lines()
        .filter_map(|line| {
            let (key, value) = line.split_once('=')?;
            let key = key.trim().to_ascii_lowercase();
            let index = key
                .strip_prefix("file")
                .and_then(|index| index.parse::<usize>().ok())?;
            let value = value.trim();
            is_http_url(value).then(|| (index, value.to_string()))
        })
        .collect::<Vec<_>>();
    entries.sort_by_key(|(index, _)| *index);
    entries.into_iter().map(|(_, url)| url).collect()
}

fn is_http_url(value: &str) -> bool {
    value
        .get(..7)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("http://"))
        || value
            .get(..8)
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"))
}

fn open_default_output(
    error_slot: Arc<Mutex<Option<String>>>,
) -> Result<(cpal::Stream, Arc<DynamicMixerController<f32>>), String> {
    let device = cpal::default_host()
        .default_output_device()
        .ok_or_else(|| String::from("no default output device"))?;
    let config = device
        .default_output_config()
        .map_err(|e| format!("default output config unavailable: {e}"))?;
    let (controller, mut mixer) =
        dynamic_mixer::mixer::<f32>(config.channels(), config.sample_rate().0);

    let on_error = move |err: cpal::StreamError| {
        logger::warn(&format!("audio output stream error: {err}"));
        if let Ok(mut slot) = error_slot.lock() {
            *slot = Some(err.to_string());
        }
    };

    macro_rules! build {
        ($sample:ty) => {
            device.build_output_stream::<$sample, _, _>(
                &config.config(),
                move |data, _| {
                    for out in data.iter_mut() {
                        *out = <$sample as cpal::Sample>::from_sample(mixer.next().unwrap_or(0.0));
                    }
                },
                on_error,
                None,
            )
        };
    }

    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => build!(f32),
        cpal::SampleFormat::I16 => build!(i16),
        cpal::SampleFormat::U16 => build!(u16),
        cpal::SampleFormat::I32 => build!(i32),
        cpal::SampleFormat::U8 => build!(u8),
        other => return Err(format!("unsupported sample format: {other:?}")),
    }
    .map_err(|e| format!("failed to build output stream: {e}"))?;

    stream
        .play()
        .map_err(|e| format!("failed to start output stream: {e}"))?;

    Ok((stream, controller))
}

fn current_default_output_device_name() -> Option<String> {
    let host = cpal::default_host();
    let device = host.default_output_device()?;
    device.name().ok()
}

pub fn current_epoch_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::{classify_non_audio_response, is_pls_response, parse_pls_entries};

    #[test]
    fn detects_shoutcast_pls_content_type_with_parameters() {
        assert!(is_pls_response(
            Some("audio/x-scpls; charset=utf-8"),
            b"[playlist]"
        ));
    }

    #[test]
    fn detects_pls_by_body_when_content_type_is_wrong() {
        assert!(is_pls_response(Some("text/plain"), b"  [playlist]\n"));
    }

    #[test]
    fn parses_file_entries_in_numeric_order_and_ignores_non_http_values() {
        let body = b"[playlist]\nFile2=https://second.example\nFile1=https://first.example\nFile3=not-a-url\n";

        assert_eq!(
            parse_pls_entries(body),
            vec![
                String::from("https://first.example"),
                String::from("https://second.example"),
            ]
        );
    }

    #[test]
    fn classifies_html_responses_as_non_audio() {
        assert!(
            classify_non_audio_response(Some("text/html"), b"<!DOCTYPE html>")
                .unwrap()
                .contains("not a radio stream")
        );
        assert!(
            classify_non_audio_response(None, b"<html><body>hello</body></html>")
                .unwrap()
                .contains("HTML instead of audio")
        );
    }

    #[test]
    fn classifies_html_even_when_prefix_has_invalid_utf8_before_tag() {
        let invalid_prefix = b"\x00\xFF\xFE<html><body>hello</body></html>";
        let message = classify_non_audio_response(None, invalid_prefix)
            .expect("invalid UTF-8 prefix should still be recognized as HTML");
        assert!(message.contains("HTML instead of audio"));
    }
}
