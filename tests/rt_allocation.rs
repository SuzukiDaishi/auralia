use auralia::{
    ids::{
        BusIndex, DspGraphIndex, MediaDescriptorIndex, NodeIndex, PropertySetIndex, ResourceId,
        ResourceIndex,
    },
    ir::{
        BlendCurve, BuiltinDsp, BusDefinition, ControlDefinition, ControlKind, ControlValue,
        ControlValueType, DspGraph, DspProcessor, EventDefinition, MediaClass, MediaDescriptor,
        MediaEncoding, MediaResidency, Node, NodeKind, NodePayload, Program,
    },
    property::{PropertyId, PropertyValue},
    runtime::{PcmMedia, Runtime, RuntimeConfig},
    time::TimeTick,
};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

struct CountingAllocator;

static COUNT_ALLOCATIONS: AtomicBool = AtomicBool::new(false);
static ALLOCATION_COUNT: AtomicUsize = AtomicUsize::new(0);
static DEALLOCATION_COUNT: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNT_ALLOCATIONS.load(Ordering::Relaxed) {
            ALLOCATION_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if COUNT_ALLOCATIONS.load(Ordering::Relaxed) {
            ALLOCATION_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if COUNT_ALLOCATIONS.load(Ordering::Relaxed) {
            DEALLOCATION_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if COUNT_ALLOCATIONS.load(Ordering::Relaxed) {
            ALLOCATION_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL_ALLOCATOR: CountingAllocator = CountingAllocator;

fn rid(value: u8) -> ResourceId {
    ResourceId([value; 16])
}

#[test]
fn render_path_does_not_allocate() {
    let event_id = rid(1);
    let media_id = rid(2);
    let bus_id = rid(3);
    let parameter_id = rid(5);
    let mut properties = BTreeMap::new();
    properties.insert(PropertyId::GAIN_DB, PropertyValue::F32(0.0));
    properties.insert(PropertyId::PRIORITY, PropertyValue::U32(50));
    let program = Program {
        property_sets: vec![BTreeMap::new(), properties],
        nodes: vec![
            Node {
                kind: NodeKind::AudioSource,
                flags: 0,
                resource_index: ResourceIndex::INVALID,
                stable_identity: [1; 16],
                property_set: PropertySetIndex(1),
                payload: NodePayload::AudioSource {
                    media: MediaDescriptorIndex(0),
                    start_source_sample: 0,
                    end_source_sample: None,
                    loop_start: None,
                    loop_end: None,
                },
            },
            Node {
                kind: NodeKind::AudioSource,
                flags: 0,
                resource_index: ResourceIndex::INVALID,
                stable_identity: [2; 16],
                property_set: PropertySetIndex(1),
                payload: NodePayload::AudioSource {
                    media: MediaDescriptorIndex(0),
                    start_source_sample: 0,
                    end_source_sample: None,
                    loop_start: None,
                    loop_end: None,
                },
            },
            Node {
                kind: NodeKind::Blend1D,
                flags: 0,
                resource_index: ResourceIndex::INVALID,
                stable_identity: [3; 16],
                property_set: PropertySetIndex(0),
                payload: NodePayload::Blend1D {
                    parameter: parameter_id,
                    curve: BlendCurve::Linear,
                    release: TimeTick(0),
                    points: vec![(0.0, NodeIndex(0)), (1.0, NodeIndex(1))],
                },
            },
        ],
        events: vec![EventDefinition {
            resource_id: event_id,
            name: "Tone".into(),
            root: NodeIndex(2),
            categories: vec![],
            output_bus: BusIndex(0),
            property_set: PropertySetIndex(0),
            flags: 0,
        }],
        controls: vec![ControlDefinition {
            resource_id: parameter_id,
            name: "RT parameter".into(),
            kind: ControlKind::Parameter,
            value_type: ControlValueType::F32,
            default: ControlValue::F32(0.0),
            min: Some(0.0),
            max: Some(1.0),
            enum_values: vec![],
            flags: 0,
        }],
        buses: vec![BusDefinition {
            resource_id: bus_id,
            name: "Master".into(),
            parent: BusIndex::INVALID,
            property_set: PropertySetIndex(0),
            dsp_graph: DspGraphIndex(0),
            sends: vec![],
            is_master: true,
        }],
        dsp_graphs: vec![DspGraph {
            processors: vec![DspProcessor::Builtin(BuiltinDsp::Gain { gain_db: -6.0 })],
        }],
        media: vec![MediaDescriptor {
            resource_id: media_id,
            sample_rate: 48_000,
            channels: 1,
            decoded_frames: 4,
            loop_start: None,
            loop_end: None,
            class: MediaClass::ShortSfx,
            residency: MediaResidency::Resident,
            prefetch: TimeTick(0),
            encoding: MediaEncoding::PcmF32,
            source_sha256: [0; 32],
        }],
        exports: BTreeMap::from([("Tone".into(), event_id)]),
        default_entry: Some(event_id),
        ..Program::default()
    };
    let media = vec![PcmMedia {
        resource_id: media_id,
        sample_rate: 48_000,
        channels: 1,
        frames: Arc::from([0.25, 0.5, -0.25, -0.5]),
    }];

    let mut config = RuntimeConfig::default();
    config.max_event_instances = 4;
    config.max_snapshot_instances = 2;
    config.max_bank_handles = 2;
    config.max_logical_voices = 4;
    config.max_physical_voices = 4;
    config.command_queue_capacity = 1024;
    config.critical_callback_capacity = 8;
    let mut runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let bank = control.mount_program(rid(4), 0, program, media).unwrap();
    let event = control.event_create(bank, event_id).unwrap();
    control.event_start(event).unwrap();
    control
        .event_set_parameter_at(event, parameter_id, 0.5, 2)
        .unwrap();
    control
        .event_ramp_parameter(
            event,
            parameter_id,
            1.0,
            TimeTick::from_authoring_samples(3, 48_000).unwrap(),
        )
        .unwrap();
    let mut output = [0.0; 8];

    ALLOCATION_COUNT.store(0, Ordering::Relaxed);
    DEALLOCATION_COUNT.store(0, Ordering::Relaxed);
    COUNT_ALLOCATIONS.store(true, Ordering::SeqCst);
    runtime.render(4, &mut output).unwrap();
    COUNT_ALLOCATIONS.store(false, Ordering::SeqCst);

    assert_eq!(ALLOCATION_COUNT.load(Ordering::SeqCst), 0);
    assert_eq!(DEALLOCATION_COUNT.load(Ordering::SeqCst), 0);
    assert!(output.iter().all(|sample| sample.is_finite()));
    assert!(output.iter().any(|sample| sample.abs() > 1.0e-6));
}
