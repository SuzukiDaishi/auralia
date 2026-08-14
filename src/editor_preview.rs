use crate::{
    error::{AuraliaError, AuraliaResult},
    ids::{ResourceId, RuntimeHandle},
    runtime::{OutputLayout, Runtime, RuntimeConfig, RuntimeControl},
    time::TimeTick,
    toolchain::CheckedProject,
};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, Clone)]
pub struct PreviewTelemetrySnapshot {
    pub sequence: u64,
    pub sample_time: u64,
    pub peak_db: f32,
    pub rms_db: f32,
    pub cpu_percent: f32,
    pub logical_voices: u32,
    pub physical_voices: u32,
    pub xruns: u32,
    pub device_state: String,
}

#[derive(Debug)]
struct PreviewTelemetry {
    sequence: AtomicU64,
    sample_time: AtomicU64,
    peak_bits: AtomicU32,
    rms_bits: AtomicU32,
    cpu_bits: AtomicU32,
    logical_voices: AtomicU32,
    physical_voices: AtomicU32,
    xruns: AtomicU32,
    device_state: Mutex<String>,
}

pub struct PreviewService {
    control: RuntimeControl,
    bank: Mutex<RuntimeHandle>,
    active: Mutex<Option<RuntimeHandle>>,
    loop_range: Mutex<Option<(u64, u64)>>,
    symbols: Mutex<BTreeMap<String, ResourceId>>,
    telemetry: Arc<PreviewTelemetry>,
    generation: AtomicU64,
    stop: Arc<AtomicBool>,
    _stream: Option<cpal::Stream>,
    _offline_thread: Option<thread::JoinHandle<()>>,
}

impl PreviewService {
    pub fn start(checked: &CheckedProject, no_audio: bool) -> AuraliaResult<Arc<Self>> {
        if !checked.compiled.diagnostics.is_empty() {
            return Err(AuraliaError::InvalidArgument(
                "Preview Runtime requires a diagnostic-free compile".into(),
            ));
        }
        let telemetry = Arc::new(PreviewTelemetry {
            sequence: AtomicU64::new(0),
            sample_time: AtomicU64::new(0),
            peak_bits: AtomicU32::new((-120.0_f32).to_bits()),
            rms_bits: AtomicU32::new((-120.0_f32).to_bits()),
            cpu_bits: AtomicU32::new(0.0_f32.to_bits()),
            logical_voices: AtomicU32::new(0),
            physical_voices: AtomicU32::new(0),
            xruns: AtomicU32::new(0),
            device_state: Mutex::new(if no_audio {
                "no-audio-offline".into()
            } else {
                "starting".into()
            }),
        });
        let stop = Arc::new(AtomicBool::new(false));
        let (mut runtime, mut control, mut bank) = create_runtime(checked, 48_000)?;
        let symbols = source_symbols(checked);

        let mut stream = None;
        let mut offline_thread = None;
        if !no_audio {
            match start_default_device(runtime, telemetry.clone()) {
                Ok(device_stream) => {
                    stream = Some(device_stream);
                    *telemetry.device_state.lock().expect("device state") = "default-device".into();
                }
                Err(error) => {
                    let (fallback_runtime, fallback_control, fallback_bank) =
                        create_runtime(checked, 48_000)?;
                    runtime = fallback_runtime;
                    control = fallback_control;
                    bank = fallback_bank;
                    *telemetry.device_state.lock().expect("device state") =
                        format!("device-unavailable: {error}");
                    offline_thread =
                        Some(start_offline_pump(runtime, telemetry.clone(), stop.clone()));
                }
            }
        } else {
            offline_thread = Some(start_offline_pump(runtime, telemetry.clone(), stop.clone()));
        }
        Ok(Arc::new(Self {
            control,
            bank: Mutex::new(bank),
            active: Mutex::new(None),
            loop_range: Mutex::new(None),
            symbols: Mutex::new(symbols),
            telemetry,
            generation: AtomicU64::new(1),
            stop,
            _stream: stream,
            _offline_thread: offline_thread,
        }))
    }

    pub fn reload(&self, checked: &CheckedProject) -> AuraliaResult<u64> {
        let bank = self.control.mount_program_with_plugins(
            ResourceId::ZERO,
            0,
            checked.compiled.program.clone(),
            checked.compiled.media.clone(),
            checked.compiled.plugin_modules.clone(),
        )?;
        *self
            .bank
            .lock()
            .map_err(|_| AuraliaError::Internal("preview bank lock".into()))? = bank;
        *self
            .symbols
            .lock()
            .map_err(|_| AuraliaError::Internal("preview symbol lock".into()))? =
            source_symbols(checked);
        Ok(self.generation.fetch_add(1, Ordering::AcqRel) + 1)
    }

    pub fn play_symbol(&self, symbol: &str) -> AuraliaResult<RuntimeHandle> {
        let resource = *self
            .symbols
            .lock()
            .map_err(|_| AuraliaError::Internal("preview symbol lock".into()))?
            .get(symbol)
            .ok_or_else(|| {
                AuraliaError::InvalidArgument(format!("playable symbol not found: {symbol}"))
            })?;
        let bank = *self
            .bank
            .lock()
            .map_err(|_| AuraliaError::Internal("preview bank lock".into()))?;
        let handle = self.control.event_play(bank, resource)?;
        *self
            .active
            .lock()
            .map_err(|_| AuraliaError::Internal("preview event lock".into()))? = Some(handle);
        Ok(handle)
    }

    pub fn set_playing(&self, playing: bool) -> AuraliaResult<()> {
        if let Some(handle) = *self
            .active
            .lock()
            .map_err(|_| AuraliaError::Internal("preview event lock".into()))?
        {
            self.control.event_pause(handle, !playing)?;
        }
        Ok(())
    }

    pub fn play_or_resume(&self, symbol: &str) -> AuraliaResult<RuntimeHandle> {
        if let Some(handle) = *self
            .active
            .lock()
            .map_err(|_| AuraliaError::Internal("preview event lock".into()))?
        {
            self.control.event_pause(handle, false)?;
            Ok(handle)
        } else {
            self.play_symbol(symbol)
        }
    }

    pub fn stop(&self) -> AuraliaResult<()> {
        if let Some(handle) = self
            .active
            .lock()
            .map_err(|_| AuraliaError::Internal("preview event lock".into()))?
            .take()
        {
            self.control.event_stop(handle, TimeTick(0))?;
        }
        Ok(())
    }

    pub fn seek_samples(&self, samples: u64) -> AuraliaResult<()> {
        if let Some(handle) = *self
            .active
            .lock()
            .map_err(|_| AuraliaError::Internal("preview event lock".into()))?
        {
            self.control.event_seek(handle, TimeTick(samples))?;
        }
        Ok(())
    }

    pub fn set_loop(&self, enabled: bool, start: u64, end: u64) -> AuraliaResult<()> {
        if enabled && start >= end {
            return Err(AuraliaError::InvalidArgument(
                "Preview loop must use a non-empty half-open range".into(),
            ));
        }
        *self
            .loop_range
            .lock()
            .map_err(|_| AuraliaError::Internal("preview loop lock".into()))? =
            enabled.then_some((start, end));
        Ok(())
    }

    pub fn maintain_loop(&self) -> AuraliaResult<()> {
        let range = *self
            .loop_range
            .lock()
            .map_err(|_| AuraliaError::Internal("preview loop lock".into()))?;
        let active = *self
            .active
            .lock()
            .map_err(|_| AuraliaError::Internal("preview event lock".into()))?;
        if let (Some((start, end)), Some(handle)) = (range, active)
            && self.control.event_get_position(handle)?.0 >= end
        {
            self.control.event_seek(handle, TimeTick(start))?;
        }
        Ok(())
    }

    pub fn transport_position(&self) -> u64 {
        self.active
            .lock()
            .ok()
            .and_then(|active| *active)
            .and_then(|handle| self.control.event_get_position(handle).ok())
            .map(|position| position.0)
            .unwrap_or(0)
    }

    pub fn transport_duration(&self) -> Option<u64> {
        self.active
            .lock()
            .ok()
            .and_then(|active| *active)
            .and_then(|handle| self.control.event_get_duration_hint(handle).ok().flatten())
            .map(|duration| duration.0)
    }

    pub fn telemetry(&self) -> PreviewTelemetrySnapshot {
        PreviewTelemetrySnapshot {
            sequence: self.telemetry.sequence.load(Ordering::Acquire),
            sample_time: self.telemetry.sample_time.load(Ordering::Acquire),
            peak_db: f32::from_bits(self.telemetry.peak_bits.load(Ordering::Acquire)),
            rms_db: f32::from_bits(self.telemetry.rms_bits.load(Ordering::Acquire)),
            cpu_percent: f32::from_bits(self.telemetry.cpu_bits.load(Ordering::Acquire)),
            logical_voices: self.telemetry.logical_voices.load(Ordering::Acquire),
            physical_voices: self.telemetry.physical_voices.load(Ordering::Acquire),
            xruns: self.telemetry.xruns.load(Ordering::Acquire),
            device_state: self
                .telemetry
                .device_state
                .lock()
                .map(|value| value.clone())
                .unwrap_or_else(|_| "faulted".into()),
        }
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }
}

impl Drop for PreviewService {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

fn create_runtime(
    checked: &CheckedProject,
    sample_rate: u32,
) -> AuraliaResult<(Runtime, RuntimeControl, RuntimeHandle)> {
    let mut config = RuntimeConfig {
        sample_rate,
        output_layout: OutputLayout::Stereo,
        ..RuntimeConfig::default()
    };
    config.max_block_frames = 1024;
    let runtime = Runtime::new(config)?;
    let control = runtime.control();
    let bank = control.mount_program_with_plugins(
        ResourceId::ZERO,
        0,
        checked.compiled.program.clone(),
        checked.compiled.media.clone(),
        checked.compiled.plugin_modules.clone(),
    )?;
    Ok((runtime, control, bank))
}

fn source_symbols(checked: &CheckedProject) -> BTreeMap<String, ResourceId> {
    checked
        .compiled
        .source_spans
        .iter()
        .map(|(resource, span)| (span.symbol.clone(), *resource))
        .collect()
}

fn start_offline_pump(
    mut runtime: Runtime,
    telemetry: Arc<PreviewTelemetry>,
    stop: Arc<AtomicBool>,
) -> thread::JoinHandle<()> {
    thread::Builder::new()
        .name("auralia-preview-offline".into())
        .spawn(move || {
            let mut output = vec![0.0_f32; 480 * 2];
            while !stop.load(Ordering::Acquire) {
                render_block(&mut runtime, 480, &mut output, &telemetry);
                thread::sleep(Duration::from_millis(10));
            }
        })
        .expect("offline preview thread")
}

fn start_default_device(
    runtime: Runtime,
    telemetry: Arc<PreviewTelemetry>,
) -> Result<cpal::Stream, String> {
    let host = cpal::default_host();
    let Some(device) = host.default_output_device() else {
        return Err("no default output device".into());
    };
    let config = match device.default_output_config() {
        Ok(config) => config,
        Err(error) => return Err(error.to_string()),
    };
    if config.sample_format() != cpal::SampleFormat::F32
        || config.channels() != 2
        || config.sample_rate() != 48_000
    {
        return Err(format!(
            "unsupported default format {:?}/{}ch/{}Hz; offline pump active",
            config.sample_format(),
            config.channels(),
            config.sample_rate()
        ));
    }
    let stream_config: cpal::StreamConfig = config.into();
    let telemetry_for_error = telemetry.clone();
    let mut callback_runtime = runtime;
    let stream = match device.build_output_stream(
        &stream_config,
        move |output: &mut [f32], _| {
            let frames = (output.len() / 2) as u32;
            render_block(&mut callback_runtime, frames, output, &telemetry);
        },
        move |error| {
            telemetry_for_error.xruns.fetch_add(1, Ordering::Relaxed);
            if let Ok(mut state) = telemetry_for_error.device_state.lock() {
                *state = format!("device-error: {error}");
            }
        },
        None,
    ) {
        Ok(stream) => stream,
        Err(error) => return Err(error.to_string()),
    };
    if let Err(error) = stream.play() {
        return Err(error.to_string());
    }
    Ok(stream)
}

fn render_block(
    runtime: &mut Runtime,
    frames: u32,
    output: &mut [f32],
    telemetry: &PreviewTelemetry,
) {
    let started = Instant::now();
    let result = runtime.render(frames, output);
    let elapsed = started.elapsed().as_secs_f32();
    if result.is_err() {
        telemetry.xruns.fetch_add(1, Ordering::Relaxed);
        output.fill(0.0);
    }
    let peak = output
        .iter()
        .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
    let rms = if output.is_empty() {
        0.0
    } else {
        (output.iter().map(|sample| sample * sample).sum::<f32>() / output.len() as f32).sqrt()
    };
    let block_seconds = frames as f32 / 48_000.0;
    telemetry.sequence.fetch_add(1, Ordering::Release);
    telemetry
        .sample_time
        .store(runtime.sample_time(), Ordering::Release);
    telemetry
        .peak_bits
        .store(linear_to_db(peak).to_bits(), Ordering::Release);
    telemetry
        .rms_bits
        .store(linear_to_db(rms).to_bits(), Ordering::Release);
    telemetry.cpu_bits.store(
        (elapsed / block_seconds * 100.0).to_bits(),
        Ordering::Release,
    );
    telemetry
        .logical_voices
        .store(runtime.logical_voice_count(), Ordering::Release);
    telemetry
        .physical_voices
        .store(runtime.physical_voice_count(), Ordering::Release);
}

fn linear_to_db(value: f32) -> f32 {
    if value <= 1e-9 {
        // Telemetry crosses a JSON boundary, where non-finite numbers are not
        // representable. Keep silence explicit and sortable instead of
        // allowing it to become `null` in the host or WebSocket payload.
        -120.0
    } else {
        (20.0 * value.log10()).max(-120.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_preview_pump_renders_real_project_audio_and_telemetry() {
        let temporary = tempfile::tempdir().unwrap();
        let created = crate::scaffold::create_project(temporary.path(), "PreviewAudio").unwrap();
        let checked = crate::toolchain::check_project(&created.root).unwrap();
        let preview = PreviewService::start(&checked, true).unwrap();
        preview.play_symbol("PlayDemo").unwrap();
        for _ in 0..100 {
            let telemetry = preview.telemetry();
            if telemetry.sequence > 0 && telemetry.peak_db.is_finite() {
                assert!(telemetry.peak_db > -80.0);
                assert!(telemetry.sample_time > 0);
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("Preview Runtime did not publish non-zero audio telemetry");
    }
}
