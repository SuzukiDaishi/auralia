//! WebCLAP 1 adapter for the CLAP C ABI encoded in wasm32 linear memory.
//!
//! The adapter deliberately exposes a small, deterministic surface to the
//! realtime runtime. It imports nothing, allocates all process buffers before
//! activation, applies a per-block fuel budget, rejects memory growth, and
//! converts traps/non-finite samples to bypass or silence.

use crate::error::{AuraliaError, AuraliaResult};
use serde::{Deserialize, Serialize};
use wasmi::{Config, Engine, Func, Instance, Linker, Memory, Module, Ref, Store, Table, Val};

const PLUGIN_FACTORY_ID: &[u8] = b"clap.plugin-factory\0";
const EXT_PARAMS: &[u8] = b"clap.params\0";
const EXT_LATENCY: &[u8] = b"clap.latency\0";
const EXT_WEBVIEW: &[u8] = b"clap.webview/3\0";
const PLUGIN_STRUCT_SIZE: usize = 48;
const MAX_EVENTS: usize = 256;
const NOTE_EVENT_SIZE: usize = 40;
const PARAM_EVENT_SIZE: usize = 48;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WebClapKind {
    Effect,
    Instrument,
    Generator,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum WebClapEvent {
    NoteOn {
        sample_offset: u32,
        channel: i16,
        key: i16,
        velocity: f64,
    },
    NoteOff {
        sample_offset: u32,
        channel: i16,
        key: i16,
        velocity: f64,
    },
    Parameter {
        sample_offset: u32,
        id: u32,
        value: f64,
    },
}

impl WebClapEvent {
    fn sample_offset(self) -> u32 {
        match self {
            Self::NoteOn { sample_offset, .. }
            | Self::NoteOff { sample_offset, .. }
            | Self::Parameter { sample_offset, .. } => sample_offset,
        }
    }

    fn order(self) -> u8 {
        match self {
            Self::NoteOff { .. } => 0,
            Self::Parameter { .. } => 1,
            Self::NoteOn { .. } => 2,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WebClapParameterInfo {
    pub id: u32,
    pub flags: u32,
    pub name: String,
    pub module: String,
    pub min: f64,
    pub max: f64,
    pub default: f64,
}

struct HostState {
    event_ptrs: Vec<u32>,
}

impl Default for HostState {
    fn default() -> Self {
        Self {
            event_ptrs: Vec::with_capacity(MAX_EVENTS),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct ProcessMemory {
    process: u32,
    input_audio: u32,
    output_audio: u32,
    event_list: u32,
    events: u32,
    message: u32,
    max_frames: u32,
}

pub struct WebClapInstance {
    store: Store<HostState>,
    _instance: Instance,
    memory: Memory,
    table: Table,
    plugin: u32,
    kind: WebClapKind,
    process_memory: ProcessMemory,
    process_fn: u32,
    reset_fn: u32,
    stop_fn: u32,
    deactivate_fn: u32,
    destroy_fn: u32,
    params_ext: u32,
    webview_ext: u32,
    parameters: Vec<WebClapParameterInfo>,
    parameter_values: Vec<(u32, f64)>,
    latency_samples: u32,
    memory_size_after_activate: usize,
    fuel_per_block: u64,
    faulted: bool,
}

impl std::fmt::Debug for WebClapInstance {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WebClapInstance")
            .field("kind", &self.kind)
            .field("parameters", &self.parameters.len())
            .field("latency_samples", &self.latency_samples)
            .field("faulted", &self.faulted)
            .finish_non_exhaustive()
    }
}

impl WebClapInstance {
    pub fn new(
        wasm: &[u8],
        kind: WebClapKind,
        sample_rate: u32,
        max_frames: u32,
        fuel_per_block: u64,
    ) -> AuraliaResult<Self> {
        if sample_rate == 0 || max_frames == 0 || max_frames > 16_384 || fuel_per_block == 0 {
            return Err(AuraliaError::InvalidArgument(
                "invalid WebCLAP activation configuration".into(),
            ));
        }
        let mut config = Config::default();
        config.consume_fuel(true);
        let engine = Engine::new(&config);
        let module = Module::new(&engine, wasm).map_err(invalid_wasm)?;
        if module.imports().next().is_some() {
            return Err(AuraliaError::InvalidBank(
                "WebCLAP v1 modules must import nothing".into(),
            ));
        }
        let mut store = Store::new(&engine, HostState::default());
        store
            .set_fuel(fuel_per_block.saturating_mul(32))
            .map_err(internal_wasm)?;
        let linker = Linker::<HostState>::new(&engine);
        let instance = linker
            .instantiate_and_start(&mut store, &module)
            .map_err(invalid_wasm)?;
        let memory = instance
            .get_memory(&store, "memory")
            .ok_or_else(|| AuraliaError::InvalidBank("WebCLAP memory export missing".into()))?;
        let table = instance
            .get_table(&store, "__indirect_function_table")
            .ok_or_else(|| AuraliaError::InvalidBank("WebCLAP function table missing".into()))?;
        if let Some(initialize) = instance.get_func(&store, "_initialize") {
            initialize
                .typed::<(), ()>(&store)
                .map_err(invalid_wasm)?
                .call(&mut store, ())
                .map_err(invalid_wasm)?;
        }
        let malloc = instance
            .get_typed_func::<i32, i32>(&store, "malloc")
            .map_err(|error| AuraliaError::InvalidBank(format!("WebCLAP malloc: {error}")))?;

        let clap_entry =
            if let Ok(function) = instance.get_typed_func::<(), i32>(&store, "clap_entry") {
                function
                    .call(&mut store, ())
                    .map_err(invalid_wasm)
                    .and_then(|value| {
                        u32::try_from(value).map_err(|_| {
                            AuraliaError::InvalidBank(
                                "WebCLAP clap_entry returned a negative offset".into(),
                            )
                        })
                    })?
            } else {
                instance
                    .get_global(&store, "clap_entry")
                    .and_then(|global| global.get(&store).i32())
                    .and_then(|value| u32::try_from(value).ok())
                    .ok_or_else(|| AuraliaError::InvalidBank("WebCLAP clap_entry missing".into()))?
            };
        if clap_entry == 0 {
            return Err(AuraliaError::InvalidBank(
                "WebCLAP clap_entry returned zero".into(),
            ));
        }
        let entry = read_words(&memory, &store, clap_entry, 6)?;
        if entry[0] != 1 || entry[3] == 0 || entry[5] == 0 {
            return Err(AuraliaError::InvalidBank(
                "invalid WebCLAP clap_entry vtable".into(),
            ));
        }
        call_i32_i32(&table, &mut store, entry[3], 0)?;

        let factory_id = alloc_bytes(&malloc, &memory, &mut store, PLUGIN_FACTORY_ID)?;
        let factory = call_i32_i32(&table, &mut store, entry[5], factory_id as i32)?;
        if factory <= 0 {
            return Err(AuraliaError::InvalidBank(
                "WebCLAP plugin factory is unavailable".into(),
            ));
        }
        let factory_words = read_words(&memory, &store, factory as u32, 3)?;
        let count = call_i32_i32(&table, &mut store, factory_words[0], factory)?;
        if count != 1 {
            return Err(AuraliaError::InvalidBank(format!(
                "WebCLAP v1 requires one plugin descriptor, found {count}"
            )));
        }
        let descriptor = call_i32_i32_i32(&table, &mut store, factory_words[1], factory, 0)?;
        if descriptor <= 0 {
            return Err(AuraliaError::InvalidBank(
                "WebCLAP descriptor is unavailable".into(),
            ));
        }
        let descriptor_words = read_words(&memory, &store, descriptor as u32, 12)?;
        let plugin_id = descriptor_words[3];
        let plugin = call_i32_i32_i32_i32(
            &table,
            &mut store,
            factory_words[2],
            factory,
            0,
            plugin_id as i32,
        )?;
        if plugin <= 0 {
            return Err(AuraliaError::InvalidBank(
                "WebCLAP create_plugin failed".into(),
            ));
        }
        let plugin = plugin as u32;
        let plugin_words = read_words(&memory, &store, plugin, PLUGIN_STRUCT_SIZE / 4)?;
        if plugin_words[2] == 0
            || plugin_words[4] == 0
            || plugin_words[6] == 0
            || plugin_words[9] == 0
        {
            return Err(AuraliaError::InvalidBank(
                "WebCLAP plugin lifecycle vtable is incomplete".into(),
            ));
        }
        if call_i32_i32(&table, &mut store, plugin_words[2], plugin as i32)? == 0 {
            return Err(AuraliaError::InvalidBank("WebCLAP init failed".into()));
        }

        let params_ext = get_extension(
            &malloc,
            &memory,
            &table,
            &mut store,
            plugin,
            plugin_words[10],
            EXT_PARAMS,
        )?;
        let webview_ext = get_extension(
            &malloc,
            &memory,
            &table,
            &mut store,
            plugin,
            plugin_words[10],
            EXT_WEBVIEW,
        )?;
        let latency_ext = get_extension(
            &malloc,
            &memory,
            &table,
            &mut store,
            plugin,
            plugin_words[10],
            EXT_LATENCY,
        )?;
        let parameters =
            enumerate_parameters(&malloc, &memory, &table, &mut store, plugin, params_ext)?;
        let parameter_values = parameters
            .iter()
            .map(|parameter| (parameter.id, parameter.default))
            .collect();
        let latency_samples = if latency_ext == 0 {
            0
        } else {
            let get = read_u32(&memory, &store, latency_ext)?;
            call_i32_i32(&table, &mut store, get, plugin as i32)?.max(0) as u32
        };

        let process_memory = allocate_process_memory(
            &malloc,
            &memory,
            &mut store,
            max_frames,
            kind == WebClapKind::Effect,
        )?;
        install_event_callbacks(&table, &memory, &mut store, process_memory.event_list)?;
        let activated = call_i32_f64_i32_i32_i32(
            &table,
            &mut store,
            plugin_words[4],
            plugin as i32,
            sample_rate as f64,
            1,
            max_frames as i32,
        )?;
        if activated == 0 || call_i32_i32(&table, &mut store, plugin_words[6], plugin as i32)? == 0
        {
            return Err(AuraliaError::InvalidBank(
                "WebCLAP activate/start_processing failed".into(),
            ));
        }
        let memory_size_after_activate = memory.data_size(&store);
        Ok(Self {
            store,
            _instance: instance,
            memory,
            table,
            plugin,
            kind,
            process_memory,
            process_fn: plugin_words[9],
            reset_fn: plugin_words[8],
            stop_fn: plugin_words[7],
            deactivate_fn: plugin_words[5],
            destroy_fn: plugin_words[3],
            params_ext,
            webview_ext,
            parameters,
            parameter_values,
            latency_samples,
            memory_size_after_activate,
            fuel_per_block,
            faulted: false,
        })
    }

    pub fn kind(&self) -> WebClapKind {
        self.kind
    }

    pub fn parameters(&self) -> &[WebClapParameterInfo] {
        &self.parameters
    }

    pub fn latency_samples(&self) -> u32 {
        self.latency_samples
    }

    pub fn is_faulted(&self) -> bool {
        self.faulted
    }

    pub fn set_parameter(&mut self, id: u32, value: f64) -> AuraliaResult<()> {
        let info = self
            .parameters
            .iter()
            .find(|parameter| parameter.id == id)
            .ok_or_else(|| {
                AuraliaError::InvalidArgument(format!("unknown WebCLAP parameter {id}"))
            })?;
        if !value.is_finite() || value < info.min || value > info.max {
            return Err(AuraliaError::InvalidArgument(format!(
                "WebCLAP parameter {id} is outside [{}, {}]",
                info.min, info.max
            )));
        }
        self.flush_events(&[WebClapEvent::Parameter {
            sample_offset: 0,
            id,
            value,
        }])?;
        if let Some((_, current)) = self
            .parameter_values
            .iter_mut()
            .find(|(parameter_id, _)| *parameter_id == id)
        {
            *current = value;
        }
        Ok(())
    }

    pub fn save_state(&self) -> Vec<u8> {
        let mut state = Vec::with_capacity(12 + self.parameter_values.len() * 12);
        state.extend_from_slice(b"AWC1");
        state.extend_from_slice(&1_u32.to_le_bytes());
        state.extend_from_slice(&(self.parameter_values.len() as u32).to_le_bytes());
        for (id, value) in &self.parameter_values {
            state.extend_from_slice(&id.to_le_bytes());
            state.extend_from_slice(&value.to_le_bytes());
        }
        state
    }

    pub fn load_state(&mut self, state: &[u8]) -> AuraliaResult<()> {
        if state.len() < 12 || &state[..4] != b"AWC1" {
            return Err(AuraliaError::InvalidArgument(
                "invalid WebCLAP state header".into(),
            ));
        }
        let version = u32::from_le_bytes(state[4..8].try_into().unwrap());
        let count = u32::from_le_bytes(state[8..12].try_into().unwrap()) as usize;
        if version != 1 || state.len() != 12 + count * 12 || state.len() > 4 * 1024 * 1024 {
            return Err(AuraliaError::InvalidArgument(
                "invalid WebCLAP state payload".into(),
            ));
        }
        for record in state[12..].chunks_exact(12) {
            let id = u32::from_le_bytes(record[..4].try_into().unwrap());
            let value = f64::from_le_bytes(record[4..12].try_into().unwrap());
            self.set_parameter(id, value)?;
        }
        Ok(())
    }

    pub fn send_ui_message(&mut self, message: &[u8]) -> AuraliaResult<bool> {
        if self.webview_ext == 0 || message.len() > 64 * 1024 {
            return Ok(false);
        }
        self.memory
            .write(
                &mut self.store,
                self.process_memory.message as usize,
                message,
            )
            .map_err(invalid_wasm)?;
        let receive = read_u32(&self.memory, &self.store, self.webview_ext + 8)?;
        let received = call_i32_i32_i32_i32(
            &self.table,
            &mut self.store,
            receive,
            self.plugin as i32,
            self.process_memory.message as i32,
            message.len() as i32,
        )?;
        Ok(received != 0)
    }

    pub fn process(
        &mut self,
        frames: u32,
        input_interleaved_stereo: &[f32],
        events: &[WebClapEvent],
    ) -> Vec<f32> {
        let mut output = vec![0.0; frames as usize * 2];
        self.process_into(frames, input_interleaved_stereo, events, &mut output);
        output
    }

    pub fn process_into(
        &mut self,
        frames: u32,
        input_interleaved_stereo: &[f32],
        events: &[WebClapEvent],
        output_interleaved_stereo: &mut [f32],
    ) -> bool {
        let input_expected = if self.kind == WebClapKind::Effect {
            frames as usize * 2
        } else {
            0
        };
        let invalid = frames == 0
            || frames > self.process_memory.max_frames
            || input_interleaved_stereo.len() != input_expected
            || output_interleaved_stereo.len() != frames as usize * 2
            || events.len() > MAX_EVENTS
            || events.windows(2).any(|pair| {
                (pair[0].sample_offset(), pair[0].order())
                    > (pair[1].sample_offset(), pair[1].order())
            })
            || events.iter().any(|event| {
                event.sample_offset() >= frames
                    || match event {
                        WebClapEvent::NoteOn {
                            channel,
                            key,
                            velocity,
                            ..
                        }
                        | WebClapEvent::NoteOff {
                            channel,
                            key,
                            velocity,
                            ..
                        } => {
                            !(0..=15).contains(channel)
                                || !(0..=127).contains(key)
                                || !velocity.is_finite()
                                || !(0.0..=1.0).contains(velocity)
                        }
                        WebClapEvent::Parameter { id, value, .. } => self
                            .parameters
                            .iter()
                            .find(|parameter| parameter.id == *id)
                            .is_none_or(|parameter| {
                                !value.is_finite()
                                    || *value < parameter.min
                                    || *value > parameter.max
                            }),
                    }
            });
        if self.faulted || invalid {
            self.faulted |= invalid;
            return self.fault_output(input_interleaved_stereo, output_interleaved_stereo);
        }
        if self.store.set_fuel(self.fuel_per_block).is_err()
            || self.write_audio(frames, input_interleaved_stereo).is_err()
            || self.write_events(events).is_err()
        {
            self.faulted = true;
            return self.fault_output(input_interleaved_stereo, output_interleaved_stereo);
        }
        if write_u32(
            &self.memory,
            &mut self.store,
            self.process_memory.process + 8,
            frames,
        )
        .is_err()
            || call_i32_i32_i32(
                &self.table,
                &mut self.store,
                self.process_fn,
                self.plugin as i32,
                self.process_memory.process as i32,
            )
            .is_err()
            || self.memory.data_size(&self.store) != self.memory_size_after_activate
            || self.read_audio(frames, output_interleaved_stereo).is_err()
            || output_interleaved_stereo
                .iter()
                .any(|sample| !sample.is_finite())
        {
            self.faulted = true;
            return self.fault_output(input_interleaved_stereo, output_interleaved_stereo);
        }
        for event in events {
            if let WebClapEvent::Parameter { id, value, .. } = *event {
                if let Some((_, current)) = self
                    .parameter_values
                    .iter_mut()
                    .find(|(parameter_id, _)| *parameter_id == id)
                {
                    *current = value;
                }
            }
        }
        true
    }

    pub fn reset(&mut self) -> AuraliaResult<()> {
        self.store
            .set_fuel(self.fuel_per_block.saturating_mul(4))
            .map_err(internal_wasm)?;
        call_i32_void(
            &self.table,
            &mut self.store,
            self.reset_fn,
            self.plugin as i32,
        )?;
        self.faulted = false;
        Ok(())
    }

    fn flush_events(&mut self, events: &[WebClapEvent]) -> AuraliaResult<()> {
        if self.params_ext == 0 {
            return Err(AuraliaError::InvalidArgument(
                "WebCLAP plugin has no parameter extension".into(),
            ));
        }
        self.write_events(events)?;
        let flush = read_u32(&self.memory, &self.store, self.params_ext + 20)?;
        call_i32_i32_i32_void(
            &self.table,
            &mut self.store,
            flush,
            self.plugin as i32,
            self.process_memory.event_list as i32,
            0,
        )
    }

    fn write_audio(&mut self, frames: u32, input: &[f32]) -> AuraliaResult<()> {
        if self.kind != WebClapKind::Effect {
            return Ok(());
        }
        let data = self.memory.data_mut(&mut self.store);
        for channel in 0..2_usize {
            for frame in 0..frames as usize {
                let offset = self.process_memory.input_audio as usize
                    + channel * self.process_memory.max_frames as usize * 4
                    + frame * 4;
                data[offset..offset + 4].copy_from_slice(&input[frame * 2 + channel].to_le_bytes());
            }
        }
        Ok(())
    }

    fn read_audio(&self, frames: u32, output: &mut [f32]) -> AuraliaResult<()> {
        let data = self.memory.data(&self.store);
        for channel in 0..2_usize {
            for frame in 0..frames as usize {
                let offset = self.process_memory.output_audio as usize
                    + channel * self.process_memory.max_frames as usize * 4
                    + frame * 4;
                output[frame * 2 + channel] =
                    f32::from_le_bytes(data[offset..offset + 4].try_into().unwrap());
            }
        }
        Ok(())
    }

    fn write_events(&mut self, events: &[WebClapEvent]) -> AuraliaResult<()> {
        self.store.data_mut().event_ptrs.clear();
        for (index, event) in events.iter().enumerate() {
            let pointer = self.process_memory.events + (index * PARAM_EVENT_SIZE) as u32;
            let mut record = [0_u8; PARAM_EVENT_SIZE];
            match *event {
                WebClapEvent::NoteOn {
                    sample_offset,
                    channel,
                    key,
                    velocity,
                }
                | WebClapEvent::NoteOff {
                    sample_offset,
                    channel,
                    key,
                    velocity,
                } => {
                    record[..4].copy_from_slice(&(NOTE_EVENT_SIZE as u32).to_le_bytes());
                    record[4..8].copy_from_slice(&sample_offset.to_le_bytes());
                    let ty: u16 = if matches!(event, WebClapEvent::NoteOn { .. }) {
                        0
                    } else {
                        1
                    };
                    record[10..12].copy_from_slice(&ty.to_le_bytes());
                    record[16..20].copy_from_slice(&(-1_i32).to_le_bytes());
                    record[20..22].copy_from_slice(&0_i16.to_le_bytes());
                    record[22..24].copy_from_slice(&channel.to_le_bytes());
                    record[24..26].copy_from_slice(&key.to_le_bytes());
                    record[32..40].copy_from_slice(&velocity.to_le_bytes());
                }
                WebClapEvent::Parameter {
                    sample_offset,
                    id,
                    value,
                } => {
                    record[..4].copy_from_slice(&(PARAM_EVENT_SIZE as u32).to_le_bytes());
                    record[4..8].copy_from_slice(&sample_offset.to_le_bytes());
                    record[10..12].copy_from_slice(&5_u16.to_le_bytes());
                    record[16..20].copy_from_slice(&id.to_le_bytes());
                    record[24..28].copy_from_slice(&(-1_i32).to_le_bytes());
                    record[28..30].copy_from_slice(&(-1_i16).to_le_bytes());
                    record[30..32].copy_from_slice(&(-1_i16).to_le_bytes());
                    record[32..34].copy_from_slice(&(-1_i16).to_le_bytes());
                    record[40..48].copy_from_slice(&value.to_le_bytes());
                }
            }
            self.memory
                .write(&mut self.store, pointer as usize, &record)
                .map_err(invalid_wasm)?;
            self.store.data_mut().event_ptrs.push(pointer);
        }
        Ok(())
    }

    fn fault_output(&self, input: &[f32], output: &mut [f32]) -> bool {
        if self.kind == WebClapKind::Effect && input.len() == output.len() {
            output.copy_from_slice(input);
        } else {
            output.fill(0.0);
        }
        false
    }
}

impl Drop for WebClapInstance {
    fn drop(&mut self) {
        let _ = self.store.set_fuel(self.fuel_per_block.saturating_mul(8));
        let _ = call_i32_void(
            &self.table,
            &mut self.store,
            self.stop_fn,
            self.plugin as i32,
        );
        let _ = call_i32_void(
            &self.table,
            &mut self.store,
            self.deactivate_fn,
            self.plugin as i32,
        );
        let _ = call_i32_void(
            &self.table,
            &mut self.store,
            self.destroy_fn,
            self.plugin as i32,
        );
    }
}

fn allocate_process_memory(
    malloc: &wasmi::TypedFunc<i32, i32>,
    memory: &Memory,
    store: &mut Store<HostState>,
    max_frames: u32,
    has_input: bool,
) -> AuraliaResult<ProcessMemory> {
    let process = alloc_zeroed(malloc, memory, store, 40)?;
    let input_buffer = alloc_zeroed(malloc, memory, store, 24)?;
    let output_buffer = alloc_zeroed(malloc, memory, store, 24)?;
    let input_channels = alloc_zeroed(malloc, memory, store, 8)?;
    let output_channels = alloc_zeroed(malloc, memory, store, 8)?;
    let input_audio = alloc_zeroed(malloc, memory, store, max_frames as usize * 2 * 4)?;
    let output_audio = alloc_zeroed(malloc, memory, store, max_frames as usize * 2 * 4)?;
    let event_list = alloc_zeroed(malloc, memory, store, 12)?;
    let events = alloc_zeroed(malloc, memory, store, MAX_EVENTS * PARAM_EVENT_SIZE)?;
    let message = alloc_zeroed(malloc, memory, store, 64 * 1024)?;
    for channel in 0..2_u32 {
        write_u32(
            memory,
            store,
            input_channels + channel * 4,
            input_audio + channel * max_frames * 4,
        )?;
        write_u32(
            memory,
            store,
            output_channels + channel * 4,
            output_audio + channel * max_frames * 4,
        )?;
    }
    write_u32(memory, store, input_buffer, input_channels)?;
    write_u32(memory, store, input_buffer + 8, 2)?;
    write_u32(memory, store, output_buffer, output_channels)?;
    write_u32(memory, store, output_buffer + 8, 2)?;
    write_u32(memory, store, process + 16, input_buffer)?;
    write_u32(memory, store, process + 20, output_buffer)?;
    write_u32(memory, store, process + 24, u32::from(has_input))?;
    write_u32(memory, store, process + 28, 1)?;
    write_u32(memory, store, process + 32, event_list)?;
    Ok(ProcessMemory {
        process,
        input_audio,
        output_audio,
        event_list,
        events,
        message,
        max_frames,
    })
}

fn install_event_callbacks(
    table: &Table,
    memory: &Memory,
    store: &mut Store<HostState>,
    event_list: u32,
) -> AuraliaResult<()> {
    let size = Func::wrap(
        &mut *store,
        |caller: wasmi::Caller<'_, HostState>, _list: i32| caller.data().event_ptrs.len() as i32,
    );
    let get = Func::wrap(
        &mut *store,
        |caller: wasmi::Caller<'_, HostState>, _list: i32, index: i32| {
            usize::try_from(index)
                .ok()
                .and_then(|index| caller.data().event_ptrs.get(index).copied())
                .unwrap_or(0) as i32
        },
    );
    let size_index = table
        .grow(&mut *store, 1, Val::from(size))
        .map_err(invalid_wasm)? as u32;
    let get_index = table
        .grow(&mut *store, 1, Val::from(get))
        .map_err(invalid_wasm)? as u32;
    write_u32(memory, store, event_list + 4, size_index)?;
    write_u32(memory, store, event_list + 8, get_index)?;
    Ok(())
}

fn enumerate_parameters(
    malloc: &wasmi::TypedFunc<i32, i32>,
    memory: &Memory,
    table: &Table,
    store: &mut Store<HostState>,
    plugin: u32,
    extension: u32,
) -> AuraliaResult<Vec<WebClapParameterInfo>> {
    if extension == 0 {
        return Ok(Vec::new());
    }
    let functions = read_words(memory, store, extension, 6)?;
    let count = call_i32_i32(table, store, functions[0], plugin as i32)?;
    if !(0..=4096).contains(&count) {
        return Err(AuraliaError::InvalidBank(
            "WebCLAP parameter count exceeds limit".into(),
        ));
    }
    let info = alloc_zeroed(malloc, memory, store, 1320)?;
    let mut parameters = Vec::with_capacity(count as usize);
    for index in 0..count {
        if call_i32_i32_i32_i32(
            table,
            store,
            functions[1],
            plugin as i32,
            index,
            info as i32,
        )? == 0
        {
            return Err(AuraliaError::InvalidBank(format!(
                "WebCLAP parameter info {index} failed"
            )));
        }
        let id = read_u32(memory, store, info)?;
        let flags = read_u32(memory, store, info + 4)?;
        let name = read_cstr(memory, store, info + 12, 256)?;
        let module = read_cstr(memory, store, info + 268, 1024)?;
        let min = read_f64(memory, store, info + 1296)?;
        let max = read_f64(memory, store, info + 1304)?;
        let default = read_f64(memory, store, info + 1312)?;
        if !min.is_finite()
            || !max.is_finite()
            || !default.is_finite()
            || min > default
            || default > max
        {
            return Err(AuraliaError::InvalidBank(format!(
                "WebCLAP parameter {id} has an invalid range"
            )));
        }
        parameters.push(WebClapParameterInfo {
            id,
            flags,
            name,
            module,
            min,
            max,
            default,
        });
    }
    parameters.sort_by_key(|parameter| parameter.id);
    if parameters.windows(2).any(|pair| pair[0].id == pair[1].id) {
        return Err(AuraliaError::InvalidBank(
            "WebCLAP parameter ids are not unique".into(),
        ));
    }
    Ok(parameters)
}

fn get_extension(
    malloc: &wasmi::TypedFunc<i32, i32>,
    memory: &Memory,
    table: &Table,
    store: &mut Store<HostState>,
    plugin: u32,
    get_extension: u32,
    name: &[u8],
) -> AuraliaResult<u32> {
    if get_extension == 0 {
        return Ok(0);
    }
    let name = alloc_bytes(malloc, memory, store, name)?;
    Ok(call_i32_i32_i32(table, store, get_extension, plugin as i32, name as i32)?.max(0) as u32)
}

fn table_func(table: &Table, store: &Store<HostState>, index: u32) -> AuraliaResult<Func> {
    match table.get(store, index as u64) {
        Some(Val::FuncRef(Ref::Val(function))) => Ok(function),
        _ => Err(AuraliaError::InvalidBank(format!(
            "WebCLAP function table index {index} is invalid"
        ))),
    }
}

fn call_i32_i32(
    table: &Table,
    store: &mut Store<HostState>,
    index: u32,
    a: i32,
) -> AuraliaResult<i32> {
    table_func(table, store, index)?
        .typed::<i32, i32>(&*store)
        .map_err(invalid_wasm)?
        .call(store, a)
        .map_err(invalid_wasm)
}

fn call_i32_i32_i32(
    table: &Table,
    store: &mut Store<HostState>,
    index: u32,
    a: i32,
    b: i32,
) -> AuraliaResult<i32> {
    table_func(table, store, index)?
        .typed::<(i32, i32), i32>(&*store)
        .map_err(invalid_wasm)?
        .call(store, (a, b))
        .map_err(invalid_wasm)
}

fn call_i32_i32_i32_i32(
    table: &Table,
    store: &mut Store<HostState>,
    index: u32,
    a: i32,
    b: i32,
    c: i32,
) -> AuraliaResult<i32> {
    table_func(table, store, index)?
        .typed::<(i32, i32, i32), i32>(&*store)
        .map_err(invalid_wasm)?
        .call(store, (a, b, c))
        .map_err(invalid_wasm)
}

fn call_i32_f64_i32_i32_i32(
    table: &Table,
    store: &mut Store<HostState>,
    index: u32,
    a: i32,
    b: f64,
    c: i32,
    d: i32,
) -> AuraliaResult<i32> {
    table_func(table, store, index)?
        .typed::<(i32, f64, i32, i32), i32>(&*store)
        .map_err(invalid_wasm)?
        .call(store, (a, b, c, d))
        .map_err(invalid_wasm)
}

fn call_i32_void(
    table: &Table,
    store: &mut Store<HostState>,
    index: u32,
    a: i32,
) -> AuraliaResult<()> {
    table_func(table, store, index)?
        .typed::<i32, ()>(&*store)
        .map_err(invalid_wasm)?
        .call(store, a)
        .map_err(invalid_wasm)
}

fn call_i32_i32_i32_void(
    table: &Table,
    store: &mut Store<HostState>,
    index: u32,
    a: i32,
    b: i32,
    c: i32,
) -> AuraliaResult<()> {
    table_func(table, store, index)?
        .typed::<(i32, i32, i32), ()>(&*store)
        .map_err(invalid_wasm)?
        .call(store, (a, b, c))
        .map_err(invalid_wasm)
}

fn alloc_zeroed(
    malloc: &wasmi::TypedFunc<i32, i32>,
    memory: &Memory,
    store: &mut Store<HostState>,
    bytes: usize,
) -> AuraliaResult<u32> {
    let pointer = malloc
        .call(
            &mut *store,
            i32::try_from(bytes).map_err(|_| {
                AuraliaError::InvalidArgument("WebCLAP allocation is too large".into())
            })?,
        )
        .map_err(invalid_wasm)?;
    let pointer = u32::try_from(pointer)
        .map_err(|_| AuraliaError::InvalidBank("WebCLAP malloc returned null".into()))?;
    if pointer == 0 {
        return Err(AuraliaError::InvalidBank(
            "WebCLAP malloc returned null".into(),
        ));
    }
    memory
        .write(&mut *store, pointer as usize, &vec![0; bytes])
        .map_err(invalid_wasm)?;
    Ok(pointer)
}

fn alloc_bytes(
    malloc: &wasmi::TypedFunc<i32, i32>,
    memory: &Memory,
    store: &mut Store<HostState>,
    bytes: &[u8],
) -> AuraliaResult<u32> {
    let pointer = alloc_zeroed(malloc, memory, store, bytes.len())?;
    memory
        .write(store, pointer as usize, bytes)
        .map_err(invalid_wasm)?;
    Ok(pointer)
}

fn read_words(
    memory: &Memory,
    store: &Store<HostState>,
    pointer: u32,
    count: usize,
) -> AuraliaResult<Vec<u32>> {
    let mut bytes = vec![0; count * 4];
    memory
        .read(store, pointer as usize, &mut bytes)
        .map_err(invalid_wasm)?;
    Ok(bytes
        .chunks_exact(4)
        .map(|word| u32::from_le_bytes(word.try_into().unwrap()))
        .collect())
}

fn read_u32(memory: &Memory, store: &Store<HostState>, pointer: u32) -> AuraliaResult<u32> {
    let mut bytes = [0; 4];
    memory
        .read(store, pointer as usize, &mut bytes)
        .map_err(invalid_wasm)?;
    Ok(u32::from_le_bytes(bytes))
}

fn write_u32(
    memory: &Memory,
    store: &mut Store<HostState>,
    pointer: u32,
    value: u32,
) -> AuraliaResult<()> {
    memory
        .write(store, pointer as usize, &value.to_le_bytes())
        .map_err(invalid_wasm)
}

fn read_f64(memory: &Memory, store: &Store<HostState>, pointer: u32) -> AuraliaResult<f64> {
    let mut bytes = [0; 8];
    memory
        .read(store, pointer as usize, &mut bytes)
        .map_err(invalid_wasm)?;
    Ok(f64::from_le_bytes(bytes))
}

fn read_cstr(
    memory: &Memory,
    store: &Store<HostState>,
    pointer: u32,
    capacity: usize,
) -> AuraliaResult<String> {
    let mut bytes = vec![0; capacity];
    memory
        .read(store, pointer as usize, &mut bytes)
        .map_err(invalid_wasm)?;
    let end = bytes.iter().position(|byte| *byte == 0).unwrap_or(capacity);
    String::from_utf8(bytes[..end].to_vec())
        .map_err(|error| AuraliaError::InvalidBank(format!("WebCLAP string is invalid: {error}")))
}

fn invalid_wasm(error: impl std::fmt::Display) -> AuraliaError {
    AuraliaError::InvalidBank(format!("WebCLAP WASM: {error}"))
}

fn internal_wasm(error: impl std::fmt::Display) -> AuraliaError {
    AuraliaError::Internal(format!("WebCLAP WASM: {error}"))
}
