//! Portable Auralia WASM processing ABI v1 host.

use crate::error::{AuraliaError, AuraliaResult};
use std::cmp::Ordering;
use wasmi::{Config, Engine, Instance, Linker, Memory, Module, Store, TypedFunc};

pub const PROCESS_LAYOUT_SIZE: usize = 96;
pub const EVENT_RECORD_SIZE: usize = 32;
pub const TRANSPORT_STATE_SIZE: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WasmTransportState {
    pub runtime_sample_start: u64,
    pub event_local_sample_start: u64,
    pub tempo_bpm: f64,
    pub time_sig_num: u32,
    pub time_sig_den: u32,
    pub flags: u32,
}

impl Default for WasmTransportState {
    fn default() -> Self {
        Self {
            runtime_sample_start: 0,
            event_local_sample_start: 0,
            tempo_bpm: 120.0,
            time_sig_num: 4,
            time_sig_den: 4,
            flags: 0,
        }
    }
}

impl WasmTransportState {
    fn validate(self) -> AuraliaResult<()> {
        if !self.tempo_bpm.is_finite()
            || self.tempo_bpm <= 0.0
            || self.time_sig_num == 0
            || self.time_sig_den == 0
        {
            return Err(AuraliaError::InvalidArgument(
                "invalid WASM transport state".into(),
            ));
        }
        Ok(())
    }

    fn encode(self, output: &mut [u8; TRANSPORT_STATE_SIZE]) {
        output[0..8].copy_from_slice(&self.runtime_sample_start.to_le_bytes());
        output[8..16].copy_from_slice(&self.event_local_sample_start.to_le_bytes());
        output[16..24].copy_from_slice(&self.tempo_bpm.to_le_bytes());
        output[24..28].copy_from_slice(&self.time_sig_num.to_le_bytes());
        output[28..32].copy_from_slice(&self.time_sig_den.to_le_bytes());
        output[32..36].copy_from_slice(&self.flags.to_le_bytes());
        output[36..40].fill(0);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum WasmPluginKind {
    AudioEffect = 1,
    Instrument = 2,
    AudioGenerator = 3,
    EventProcessor = 4,
    EventGenerator = 5,
}

impl TryFrom<i32> for WasmPluginKind {
    type Error = AuraliaError;
    fn try_from(value: i32) -> AuraliaResult<Self> {
        Ok(match value {
            1 => Self::AudioEffect,
            2 => Self::Instrument,
            3 => Self::AudioGenerator,
            4 => Self::EventProcessor,
            5 => Self::EventGenerator,
            _ => {
                return Err(AuraliaError::InvalidBank(format!(
                    "unknown WASM plugin kind {value}"
                )));
            }
        })
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct WasmEvent {
    pub event_type: u16,
    pub flags: u16,
    pub sample_offset: u32,
    pub note_or_target_id: u64,
    pub value0: f32,
    pub value1: f32,
    pub id: u32,
}

impl WasmEvent {
    pub fn validate(self, frames: u32) -> AuraliaResult<()> {
        if !(1..=9).contains(&self.event_type)
            || self.sample_offset >= frames
            || !self.value0.is_finite()
            || !self.value1.is_finite()
        {
            return Err(AuraliaError::InvalidArgument(
                "invalid WASM EventStream record".into(),
            ));
        }
        Ok(())
    }

    fn encode(self, output: &mut [u8]) {
        output[0..2].copy_from_slice(&self.event_type.to_le_bytes());
        output[2..4].copy_from_slice(&self.flags.to_le_bytes());
        output[4..8].copy_from_slice(&self.sample_offset.to_le_bytes());
        output[8..16].copy_from_slice(&self.note_or_target_id.to_le_bytes());
        output[16..20].copy_from_slice(&self.value0.to_le_bytes());
        output[20..24].copy_from_slice(&self.value1.to_le_bytes());
        output[24..28].copy_from_slice(&self.id.to_le_bytes());
        output[28..32].fill(0);
    }

    fn decode(input: &[u8], frames: u32) -> AuraliaResult<Self> {
        if u32::from_le_bytes(input[28..32].try_into().expect("record")) != 0 {
            return Err(AuraliaError::InvalidBank(
                "WASM output event reserved field is non-zero".into(),
            ));
        }
        let event = Self {
            event_type: u16::from_le_bytes(input[0..2].try_into().expect("record")),
            flags: u16::from_le_bytes(input[2..4].try_into().expect("record")),
            sample_offset: u32::from_le_bytes(input[4..8].try_into().expect("record")),
            note_or_target_id: u64::from_le_bytes(input[8..16].try_into().expect("record")),
            value0: f32::from_le_bytes(input[16..20].try_into().expect("record")),
            value1: f32::from_le_bytes(input[20..24].try_into().expect("record")),
            id: u32::from_le_bytes(input[24..28].try_into().expect("record")),
        };
        event.validate(frames)?;
        Ok(event)
    }
}

#[derive(Debug, Clone, Copy)]
struct ProcessLayout {
    input_audio_base: u32,
    output_audio_base: u32,
    input_event_base: u32,
    input_event_capacity: u32,
    output_event_base: u32,
    output_event_capacity: u32,
    output_event_count_ptr: u32,
    input_stride_frames: u32,
    output_stride_frames: u32,
    max_frames: u32,
    in_channels: u32,
    out_channels: u32,
    flags: u32,
    user_scratch_base: u64,
    user_scratch_size: u64,
    transport_state_ptr: u32,
}

impl ProcessLayout {
    fn parse(bytes: &[u8]) -> AuraliaResult<Self> {
        let u32_at = |offset| u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
        let u64_at = |offset| u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap());
        if u32_at(52) != 0 || u32_at(76) != 0 || u64_at(80) != 0 || u64_at(88) != 0 {
            return Err(AuraliaError::InvalidBank(
                "WASM ProcessLayout reserved fields are non-zero".into(),
            ));
        }
        Ok(Self {
            input_audio_base: u32_at(0),
            output_audio_base: u32_at(4),
            input_event_base: u32_at(8),
            input_event_capacity: u32_at(12),
            output_event_base: u32_at(16),
            output_event_capacity: u32_at(20),
            output_event_count_ptr: u32_at(24),
            input_stride_frames: u32_at(28),
            output_stride_frames: u32_at(32),
            max_frames: u32_at(36),
            in_channels: u32_at(40),
            out_channels: u32_at(44),
            flags: u32_at(48),
            user_scratch_base: u64_at(56),
            user_scratch_size: u64_at(64),
            transport_state_ptr: u32_at(72),
        })
    }

    fn validate(self, memory_size: usize) -> AuraliaResult<Self> {
        if self.flags != 0
            || self.input_stride_frames < self.max_frames
            || self.output_stride_frames < self.max_frames
        {
            return Err(AuraliaError::InvalidBank(
                "invalid WASM ProcessLayout flags/stride".into(),
            ));
        }
        let mut regions = Vec::with_capacity(7);
        let mut add = |base: u64, size: u64, alignment: u64, name: &'static str| {
            if size == 0 {
                return Ok(());
            }
            if base % alignment != 0
                || base
                    .checked_add(size)
                    .is_none_or(|end| end > memory_size as u64)
            {
                return Err(AuraliaError::InvalidBank(format!(
                    "WASM {name} region is out of bounds/misaligned"
                )));
            }
            regions.push((base, base + size, name));
            Ok(())
        };
        add(
            self.input_audio_base.into(),
            u64::from(self.input_stride_frames) * u64::from(self.in_channels) * 4,
            4,
            "input audio",
        )?;
        add(
            self.output_audio_base.into(),
            u64::from(self.output_stride_frames) * u64::from(self.out_channels) * 4,
            4,
            "output audio",
        )?;
        add(
            self.input_event_base.into(),
            u64::from(self.input_event_capacity) * EVENT_RECORD_SIZE as u64,
            8,
            "input events",
        )?;
        add(
            self.output_event_base.into(),
            u64::from(self.output_event_capacity) * EVENT_RECORD_SIZE as u64,
            8,
            "output events",
        )?;
        add(self.output_event_count_ptr.into(), 4, 4, "event count")?;
        add(self.user_scratch_base, self.user_scratch_size, 1, "scratch")?;
        if self.transport_state_ptr != 0 {
            add(
                self.transport_state_ptr.into(),
                TRANSPORT_STATE_SIZE as u64,
                8,
                "transport",
            )?;
        }
        regions.sort_by_key(|region| region.0);
        if regions.windows(2).any(|pair| pair[0].1 > pair[1].0) {
            return Err(AuraliaError::InvalidBank(format!(
                "WASM regions overlap: {} and {}",
                regions
                    .windows(2)
                    .find(|pair| pair[0].1 > pair[1].0)
                    .unwrap()[0]
                    .2,
                regions
                    .windows(2)
                    .find(|pair| pair[0].1 > pair[1].0)
                    .unwrap()[1]
                    .2
            )));
        }
        Ok(self)
    }
}

#[derive(Debug)]
pub struct WasmProcessOutput {
    pub audio_planar: Vec<f32>,
    pub events: Vec<WasmEvent>,
    pub silence: bool,
    pub tail_finished: bool,
    pub faulted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WasmProcessStatus {
    pub event_count: u32,
    pub silence: bool,
    pub tail_finished: bool,
    pub faulted: bool,
}

pub struct WasmPluginInstance {
    store: Store<()>,
    _instance: Instance,
    memory: Memory,
    kind: WasmPluginKind,
    instance_id: i32,
    layout: ProcessLayout,
    process: TypedFunc<(i32, i32, i32), i32>,
    reset: TypedFunc<i32, ()>,
    destroy: TypedFunc<i32, ()>,
    fuel_per_block: u64,
    faulted: bool,
}

impl std::fmt::Debug for WasmPluginInstance {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WasmPluginInstance")
            .field("kind", &self.kind)
            .field("instance_id", &self.instance_id)
            .field("faulted", &self.faulted)
            .finish_non_exhaustive()
    }
}

impl WasmPluginInstance {
    pub fn new(
        wasm: &[u8],
        sample_rate: u32,
        max_frames: u32,
        in_channels: u32,
        out_channels: u32,
        fuel_per_block: u64,
    ) -> AuraliaResult<Self> {
        if sample_rate == 0 || max_frames == 0 || fuel_per_block == 0 {
            return Err(AuraliaError::InvalidArgument(
                "invalid WASM prepare configuration".into(),
            ));
        }
        let mut config = Config::default();
        config.consume_fuel(true);
        let engine = Engine::new(&config);
        let module = Module::new(&engine, wasm)
            .map_err(|error| AuraliaError::InvalidBank(format!("invalid WASM module: {error}")))?;
        if module.imports().next().is_some() {
            return Err(AuraliaError::InvalidBank(
                "Core WASM modules must import nothing".into(),
            ));
        }
        let mut store = Store::new(&engine, ());
        store
            .set_fuel(fuel_per_block.saturating_mul(8))
            .map_err(|error| AuraliaError::Internal(format!("WASM fuel setup failed: {error}")))?;
        let linker = Linker::<()>::new(&engine);
        let instance = linker
            .instantiate_and_start(&mut store, &module)
            .map_err(|error| AuraliaError::InvalidBank(format!("WASM start failed: {error}")))?;
        let memory = instance
            .get_memory(&store, "memory")
            .ok_or_else(|| AuraliaError::InvalidBank("WASM memory export missing".into()))?;
        let abi = typed::<(), i32>(&instance, &store, "auralia_abi_version")?;
        let plugin_kind = typed::<(), i32>(&instance, &store, "auralia_plugin_kind")?;
        let create = typed::<(), i32>(&instance, &store, "auralia_create")?;
        let destroy = typed::<i32, ()>(&instance, &store, "auralia_destroy")?;
        let prepare =
            typed::<(i32, i32, i32, i32, i32), i32>(&instance, &store, "auralia_prepare")?;
        let layout_ptr = typed::<i32, i32>(&instance, &store, "auralia_layout_ptr")?;
        let process = typed::<(i32, i32, i32), i32>(&instance, &store, "auralia_process")?;
        let reset = typed::<i32, ()>(&instance, &store, "auralia_reset")?;
        if abi.call(&mut store, ()).ok() != Some(1) {
            return Err(AuraliaError::UnsupportedFeature(4));
        }
        let kind = WasmPluginKind::try_from(call(&plugin_kind, &mut store, ())?)?;
        match kind {
            WasmPluginKind::AudioEffect => {}
            WasmPluginKind::Instrument | WasmPluginKind::AudioGenerator if in_channels == 0 => {}
            WasmPluginKind::EventProcessor | WasmPluginKind::EventGenerator
                if in_channels == 0 && out_channels == 0 => {}
            _ => {
                return Err(AuraliaError::InvalidArgument(
                    "WASM plugin kind/channel configuration mismatch".into(),
                ));
            }
        }
        let instance_id = call(&create, &mut store, ())?;
        if instance_id <= 0 {
            return Err(AuraliaError::InvalidBank(
                "WASM create returned an invalid instance".into(),
            ));
        }
        let prepared = call(
            &prepare,
            &mut store,
            (
                instance_id,
                sample_rate as i32,
                max_frames as i32,
                in_channels as i32,
                out_channels as i32,
            ),
        )?;
        if prepared != 0 {
            return Err(AuraliaError::InvalidBank(format!(
                "WASM prepare returned {prepared}"
            )));
        }
        let pointer = call(&layout_ptr, &mut store, instance_id)?;
        let pointer = usize::try_from(pointer)
            .map_err(|_| AuraliaError::InvalidBank("negative WASM layout pointer".into()))?;
        let mut layout_bytes = [0_u8; PROCESS_LAYOUT_SIZE];
        memory
            .read(&store, pointer, &mut layout_bytes)
            .map_err(|error| AuraliaError::InvalidBank(format!("WASM layout read: {error}")))?;
        let layout = ProcessLayout::parse(&layout_bytes)?.validate(memory.data_size(&store))?;
        if layout.max_frames != max_frames
            || layout.in_channels != in_channels
            || layout.out_channels != out_channels
        {
            return Err(AuraliaError::InvalidBank(
                "WASM layout disagrees with prepare configuration".into(),
            ));
        }
        Ok(Self {
            store,
            _instance: instance,
            memory,
            kind,
            instance_id,
            layout,
            process,
            reset,
            destroy,
            fuel_per_block,
            faulted: false,
        })
    }

    pub fn kind(&self) -> WasmPluginKind {
        self.kind
    }

    pub fn is_faulted(&self) -> bool {
        self.faulted
    }

    pub fn input_event_capacity(&self) -> u32 {
        self.layout.input_event_capacity
    }

    pub fn output_event_capacity(&self) -> u32 {
        self.layout.output_event_capacity
    }

    pub fn process(
        &mut self,
        frames: u32,
        input_audio_planar: &[f32],
        input_events: &[WasmEvent],
    ) -> WasmProcessOutput {
        let mut audio_planar = vec![0.0; frames as usize * self.layout.out_channels as usize];
        let mut events = vec![WasmEvent::default(); self.layout.output_event_capacity as usize];
        let status = self.process_into(
            frames,
            input_audio_planar,
            input_events,
            &mut audio_planar,
            &mut events,
        );
        events.truncate(status.event_count as usize);
        WasmProcessOutput {
            audio_planar,
            events,
            silence: status.silence,
            tail_finished: status.tail_finished,
            faulted: status.faulted,
        }
    }

    pub fn process_into(
        &mut self,
        frames: u32,
        input_audio_planar: &[f32],
        input_events: &[WasmEvent],
        output_audio_planar: &mut [f32],
        output_events: &mut [WasmEvent],
    ) -> WasmProcessStatus {
        self.process_into_with_transport(
            frames,
            input_audio_planar,
            input_events,
            WasmTransportState::default(),
            output_audio_planar,
            output_events,
        )
    }

    pub fn process_into_with_transport(
        &mut self,
        frames: u32,
        input_audio_planar: &[f32],
        input_events: &[WasmEvent],
        transport: WasmTransportState,
        output_audio_planar: &mut [f32],
        output_events: &mut [WasmEvent],
    ) -> WasmProcessStatus {
        let output_len = frames as usize * self.layout.out_channels as usize;
        let invalid = frames == 0
            || frames > self.layout.max_frames
            || input_audio_planar.len() != frames as usize * self.layout.in_channels as usize
            || output_audio_planar.len() != output_len
            || output_events.len() < self.layout.output_event_capacity as usize
            || input_events.len() > self.layout.input_event_capacity as usize
            || input_events
                .iter()
                .any(|event| event.validate(frames).is_err())
            || transport.validate().is_err();
        if self.faulted || invalid {
            self.faulted |= invalid;
            return self.fault_output_into(input_audio_planar, output_audio_planar);
        }
        if self.store.set_fuel(self.fuel_per_block).is_err()
            || self
                .write_inputs(frames, input_audio_planar, input_events, transport)
                .is_err()
        {
            self.faulted = true;
            return self.fault_output_into(input_audio_planar, output_audio_planar);
        }
        let memory_before = self.memory.data_size(&self.store);
        let result = self.process.call(
            &mut self.store,
            (self.instance_id, frames as i32, input_events.len() as i32),
        );
        let memory_after = self.memory.data_size(&self.store);
        let Ok(status) = result else {
            self.faulted = true;
            return self.fault_output_into(input_audio_planar, output_audio_planar);
        };
        if memory_before != memory_after || status < 0 || status > 2 {
            self.faulted = true;
            return self.fault_output_into(input_audio_planar, output_audio_planar);
        }
        match self.read_outputs_into(frames, output_audio_planar, output_events) {
            Ok(event_count) => WasmProcessStatus {
                event_count,
                silence: status == 1,
                tail_finished: status == 2,
                faulted: false,
            },
            Err(_) => {
                self.faulted = true;
                self.fault_output_into(input_audio_planar, output_audio_planar)
            }
        }
    }

    pub fn reset_fault(&mut self) -> AuraliaResult<()> {
        self.store
            .set_fuel(self.fuel_per_block)
            .map_err(|_| AuraliaError::Internal("WASM fuel reset failed".into()))?;
        call(&self.reset, &mut self.store, self.instance_id)?;
        self.faulted = false;
        Ok(())
    }

    fn write_inputs(
        &mut self,
        frames: u32,
        audio: &[f32],
        events: &[WasmEvent],
        transport: WasmTransportState,
    ) -> AuraliaResult<()> {
        let data = self.memory.data_mut(&mut self.store);
        for channel in 0..self.layout.in_channels as usize {
            let base = self.layout.input_audio_base as usize
                + channel * self.layout.input_stride_frames as usize * 4;
            for frame in 0..frames as usize {
                data[base + frame * 4..base + frame * 4 + 4]
                    .copy_from_slice(&audio[channel * frames as usize + frame].to_le_bytes());
            }
        }
        let output_size =
            self.layout.output_stride_frames as usize * self.layout.out_channels as usize * 4;
        let output_base = self.layout.output_audio_base as usize;
        data[output_base..output_base + output_size].fill(0);
        for (index, event) in events.iter().enumerate() {
            let base = self.layout.input_event_base as usize + index * EVENT_RECORD_SIZE;
            event.encode(&mut data[base..base + EVENT_RECORD_SIZE]);
        }
        let count = self.layout.output_event_count_ptr as usize;
        data[count..count + 4].fill(0);
        if self.layout.transport_state_ptr != 0 {
            let mut encoded = [0_u8; TRANSPORT_STATE_SIZE];
            transport.encode(&mut encoded);
            let base = self.layout.transport_state_ptr as usize;
            data[base..base + TRANSPORT_STATE_SIZE].copy_from_slice(&encoded);
        }
        Ok(())
    }

    fn read_outputs_into(
        &self,
        frames: u32,
        audio: &mut [f32],
        events: &mut [WasmEvent],
    ) -> AuraliaResult<u32> {
        let data = self.memory.data(&self.store);
        for channel in 0..self.layout.out_channels as usize {
            let base = self.layout.output_audio_base as usize
                + channel * self.layout.output_stride_frames as usize * 4;
            for frame in 0..frames as usize {
                audio[channel * frames as usize + frame] = f32::from_le_bytes(
                    data[base + frame * 4..base + frame * 4 + 4]
                        .try_into()
                        .expect("validated layout"),
                );
            }
        }
        if audio.iter().any(|sample| !sample.is_finite()) {
            return Err(AuraliaError::InvalidBank(
                "WASM output contains NaN/Inf".into(),
            ));
        }
        let count_ptr = self.layout.output_event_count_ptr as usize;
        let count = u32::from_le_bytes(data[count_ptr..count_ptr + 4].try_into().unwrap());
        if count > self.layout.output_event_capacity {
            return Err(AuraliaError::InvalidBank(
                "WASM output event count exceeds capacity".into(),
            ));
        }
        for index in 0..count as usize {
            let base = self.layout.output_event_base as usize + index * EVENT_RECORD_SIZE;
            events[index] = WasmEvent::decode(&data[base..base + EVENT_RECORD_SIZE], frames)?;
        }
        events[..count as usize].sort_unstable_by(event_order);
        Ok(count)
    }

    fn fault_output_into(&self, input: &[f32], output: &mut [f32]) -> WasmProcessStatus {
        if self.kind == WasmPluginKind::AudioEffect
            && self.layout.in_channels == self.layout.out_channels
            && input.len() == output.len()
        {
            output.copy_from_slice(input);
        } else {
            output.fill(0.0);
        }
        WasmProcessStatus {
            event_count: 0,
            silence: self.kind != WasmPluginKind::AudioEffect,
            tail_finished: false,
            faulted: true,
        }
    }
}

impl Drop for WasmPluginInstance {
    fn drop(&mut self) {
        let _ = self.store.set_fuel(self.fuel_per_block);
        let _ = self.destroy.call(&mut self.store, self.instance_id);
    }
}

fn typed<Params, Results>(
    instance: &Instance,
    store: &Store<()>,
    name: &str,
) -> AuraliaResult<TypedFunc<Params, Results>>
where
    Params: wasmi::WasmParams,
    Results: wasmi::WasmResults,
{
    instance
        .get_typed_func(store, name)
        .map_err(|error| AuraliaError::InvalidBank(format!("WASM export {name}: {error}")))
}

fn call<Params, Results>(
    function: &TypedFunc<Params, Results>,
    store: &mut Store<()>,
    params: Params,
) -> AuraliaResult<Results>
where
    Params: wasmi::WasmParams,
    Results: wasmi::WasmResults,
{
    function
        .call(store, params)
        .map_err(|error| AuraliaError::InvalidBank(format!("WASM lifecycle trap: {error}")))
}

fn event_order(left: &WasmEvent, right: &WasmEvent) -> Ordering {
    fn class(event_type: u16) -> u8 {
        match event_type {
            2 => 0,
            3 | 4 | 5 | 6 | 9 => 1,
            8 => 2,
            7 => 3,
            1 => 4,
            _ => 5,
        }
    }
    (
        left.sample_offset,
        class(left.event_type),
        left.note_or_target_id,
        left.id,
    )
        .cmp(&(
            right.sample_offset,
            class(right.event_type),
            right.note_or_target_id,
            right.id,
        ))
}
