use auralia::{
    asd1::Value,
    attenuation::{AttenuationRecord, CurvePointQ8, CurveQ8, Interpolation, distance_mm},
    bank::{
        Bank, BankBuilder, BankFlags, BankReadPlan, Encoding, Manifest, ResourceType,
        core_supported_features, parse_bank_index,
    },
    error::DiagnosticClass,
    ids::{
        AuthoringId, BusIndex, CategoryIndex, DspGraphIndex, MediaDescriptorIndex, NodeIndex,
        ProjectNamespaceId, PropertySetIndex, ResourceId, ResourceIndex, RuntimeHandle,
    },
    io::{
        BankLoadingStage, BankMountReadKind, IoAlignment, IoBankMount, IoBankMountDriver,
        IoBankMountStatus, IoCompletionResult, IoScheduler,
    },
    ir::{
        Action, BindingDefinition, BindingInterpolation, BindingPoint, BindingRate,
        BindingTargetKind, BlendCurve, BuiltinDsp, BusDefinition, CategoryDefinition,
        ControlDefinition, ControlKind, ControlValue, ControlValueType, DspGraph, DspProcessor,
        EventDefinition, LimitPolicy, LocalizationDefinition, MediaClass, MediaDescriptor,
        MediaEncoding, MediaResidency, MissingPolicy, Node, NodeKind, NodePayload, ObjectKind,
        PluginAbi, PluginKind, PluginManifest, PluginModule, PluginParameter, Program, Send,
        SendKind, SnapshotDefinition, SnapshotTarget, Timeline, TimelineItem, TimelineItemKind,
    },
    property::{
        PropertyId, PropertyRegistry, PropertyValue, SnapshotModifier, StaticPropertyLayers,
        resolve_static,
    },
    random::{RandomSelector, SplitMix64, event_seed},
    runtime::{
        CallbackType, EventState, ExternalEventTimeDomain, PcmMedia, Runtime, RuntimeConfig,
        SpatialTransform,
    },
    time::TimeTick,
    wasm::WasmEvent,
};
use std::{collections::BTreeMap, sync::Arc};
use uuid::Uuid;

fn rid(v: u8) -> ResourceId {
    ResourceId([v; 16])
}

fn bank_wasm_plugin(kind: u32, in_channels: u32, out_channels: u32, process_body: &str) -> Vec<u8> {
    let mut layout = [0_u8; 96];
    let mut put_u32 = |offset: usize, value: u32| {
        layout[offset..offset + 4].copy_from_slice(&value.to_le_bytes())
    };
    put_u32(0, 128);
    put_u32(4, 256);
    put_u32(8, 384);
    put_u32(12, 4);
    put_u32(16, 512);
    put_u32(20, 4);
    put_u32(24, 640);
    put_u32(28, 8);
    put_u32(32, 8);
    put_u32(36, 8);
    put_u32(40, in_channels);
    put_u32(44, out_channels);
    let escaped = layout
        .iter()
        .map(|byte| format!("\\{byte:02x}"))
        .collect::<String>();
    wat::parse_str(format!(
        r#"(module
          (memory (export "memory") 1)
          (data (i32.const 0) "{escaped}")
          (func (export "auralia_abi_version") (result i32) i32.const 1)
          (func (export "auralia_plugin_kind") (result i32) i32.const {kind})
          (func (export "auralia_create") (result i32) i32.const 1)
          (func (export "auralia_destroy") (param i32))
          (func (export "auralia_prepare") (param i32 i32 i32 i32 i32) (result i32) i32.const 0)
          (func (export "auralia_layout_ptr") (param i32) (result i32) i32.const 0)
          (func (export "auralia_process") (param i32 i32 i32) (result i32)
            {process_body})
          (func (export "auralia_reset") (param i32)))"#
    ))
    .unwrap()
}

#[test]
fn identity_time_and_handle_contract() {
    let project = ProjectNamespaceId(Uuid::now_v7()).validate_v7().unwrap();
    let author = AuthoringId(Uuid::now_v7()).validate_v7().unwrap();
    let a = ResourceId::derive(project, ObjectKind::Event as u16, author);
    let b = ResourceId::derive(project, ObjectKind::Event as u16, author);
    assert_eq!(a, b);
    let handle = RuntimeHandle::new(42, 7).unwrap();
    assert_eq!(handle.slot(), 42);
    assert_eq!(handle.generation(), 7);
    assert_eq!(
        TimeTick(500_000_000).to_runtime_samples(44_100).unwrap(),
        22_050
    );
    assert_eq!(
        TimeTick(500_000_000).to_runtime_samples(48_000).unwrap(),
        24_000
    );
    assert_eq!(
        TimeTick::from_authoring_samples(24_000, 48_000).unwrap(),
        TimeTick(500_000_000)
    );
}

#[test]
fn asd1_is_canonical_and_rejects_nonminimal() {
    let value = Value::Map(BTreeMap::from([
        (1, Value::Text("Auralia".into())),
        (2, Value::F32(0.5)),
    ]));
    let bytes = value.encode().unwrap();
    assert_eq!(Value::decode(&bytes).unwrap(), value);
    assert!(Value::decode(&[0x18, 0x01]).is_err());
    assert!(Value::decode(&[0xfb, 0, 0, 0, 0, 0, 0, 0, 0]).is_err());
}

#[test]
fn bank_header_toc_and_hash_roundtrip() {
    let bank_id = rid(9);
    let manifest = Manifest {
        bank_id,
        name: "Test".into(),
        default_entry: None,
        exports: vec![],
        required_features: vec![1],
        dependencies: vec![],
        build_target: "test".into(),
        build_profile: "debug".into(),
        compiler_id: "auralia-test".into(),
        project_namespace: [7; 16],
        authoring_sample_rate: 48_000,
        presentation_table: None,
        reproducible_bytes: true,
        encoder_fingerprint: "none".into(),
    };
    let mut builder = BankBuilder::new(bank_id, BankFlags(BankFlags::STANDALONE));
    builder.add_manifest(&manifest).unwrap();
    builder
        .add(
            rid(10),
            ResourceType::PropertyTable,
            Encoding::Raw,
            8,
            Value::Map(BTreeMap::from([(
                1,
                Value::Array(vec![Value::Array(vec![])]),
            )]))
            .encode()
            .unwrap(),
        )
        .unwrap();
    builder
        .add(
            rid(11),
            ResourceType::Media,
            Encoding::PcmF32,
            16,
            vec![0; 256],
        )
        .unwrap();
    let bytes = builder.build().unwrap();
    let mut bad_magic = bytes.clone();
    bad_magic[0] ^= 0xff;
    assert!(Bank::parse(bad_magic.into(), &core_supported_features()).is_err());
    let mut bad_index_hash = bytes.clone();
    bad_index_hash[96] ^= 0xff;
    assert!(Bank::parse(bad_index_hash.into(), &core_supported_features()).is_err());
    let media_payload_offset = {
        let parsed = Bank::parse(bytes.clone().into(), &core_supported_features()).unwrap();
        parsed
            .entries
            .iter()
            .find(|entry| entry.resource_type == ResourceType::Media)
            .unwrap()
            .payload_offset as usize
    };
    let mut bad_payload = bytes.clone();
    bad_payload[media_payload_offset] ^= 0xff;
    let parsed_bad_payload = Bank::parse(bad_payload.into(), &core_supported_features()).unwrap();
    assert!(parsed_bad_payload.payload(rid(11)).is_err());
    assert_eq!(
        bytes.len() as u64,
        u64::from_le_bytes(bytes[24..32].try_into().unwrap())
    );
    assert_eq!(u16::from_le_bytes(bytes[12..14].try_into().unwrap()), 128);
    assert_eq!(u16::from_le_bytes(bytes[14..16].try_into().unwrap()), 96);
    let plan = BankReadPlan::from_header(&bytes[..128]).unwrap();
    let toc = &bytes[plan.toc_offset as usize..(plan.toc_offset + plan.toc_size) as usize];
    let manifest_bytes =
        &bytes[plan.manifest_offset as usize..(plan.manifest_offset + plan.manifest_size) as usize];
    let index = parse_bank_index(
        &bytes[..128],
        toc,
        manifest_bytes,
        &core_supported_features(),
    )
    .unwrap();
    assert_eq!(index.file_size, bytes.len() as u64);
    assert_eq!(index.manifest.name, "Test");
    let mut range_mount = IoBankMount::new(None);
    let reads = range_mount
        .accept(
            BankMountReadKind::Header,
            bytes[..range_mount.initial_read().size as usize].to_vec(),
        )
        .unwrap();
    for read in reads {
        range_mount
            .accept(
                read.kind,
                bytes[read.offset as usize..(read.offset + read.size as u64) as usize].to_vec(),
            )
            .unwrap();
    }
    let media_entry = range_mount
        .index()
        .unwrap()
        .entries
        .iter()
        .find(|entry| entry.resource_type == ResourceType::Media)
        .unwrap();
    let mandatory = range_mount.mandatory_structured_reads().unwrap();
    assert!(
        mandatory
            .iter()
            .all(|read| read.offset != media_entry.payload_offset)
    );
    for read in mandatory {
        range_mount
            .accept(
                read.kind,
                bytes[read.offset as usize..(read.offset + read.size as u64) as usize].to_vec(),
            )
            .unwrap();
    }
    assert!(range_mount.mandatory_structured_ready().unwrap());
    let parsed = Bank::parse(Arc::from(bytes), &core_supported_features()).unwrap();
    parsed.verify_all_payloads().unwrap();
    assert_eq!(parsed.manifest.name, "Test");

    let unsupported_manifest = Manifest {
        required_features: vec![u32::MAX],
        ..manifest
    };
    let mut unsupported = BankBuilder::new(bank_id, BankFlags(BankFlags::STANDALONE));
    unsupported.add_manifest(&unsupported_manifest).unwrap();
    assert!(matches!(
        Bank::parse(
            unsupported.build().unwrap().into(),
            &core_supported_features()
        ),
        Err(auralia::AuraliaError::UnsupportedFeature(u32::MAX))
    ));
}

#[test]
fn deterministic_random_and_avoid_last() {
    let mut rng = SplitMix64::new(0);
    assert_eq!(rng.draw(), 0xe220a8397b1dcdaf);
    let seed = event_seed(123, 1, rid(4));
    let mut a = RandomSelector::new(seed, 2);
    let mut b = RandomSelector::new(seed, 2);
    let children = [1, 2, 3, 4];
    let weights = [1.0; 4];
    let mut seq = Vec::new();
    for _ in 0..20 {
        let x = a.choose_weighted(&children, &weights).unwrap();
        let y = b.choose_weighted(&children, &weights).unwrap();
        assert_eq!(x, y);
        if seq.len() >= 2 {
            assert_ne!(children[x], seq[seq.len() - 1]);
            assert_ne!(children[x], seq[seq.len() - 2]);
        }
        seq.push(children[x]);
    }
}

#[test]
fn program_rejects_node_and_bus_cycles() {
    let (mut node_cycle, _, _) = runtime_program();
    node_cycle.nodes[0].kind = NodeKind::Layer;
    node_cycle.nodes[0].payload = NodePayload::Layer {
        children: vec![NodeIndex(0)],
    };
    assert!(node_cycle.validate().is_err());

    let (mut bus_cycle, _, _) = runtime_program();
    bus_cycle.buses[0].parent = BusIndex(0);
    assert!(bus_cycle.validate().is_err());
}

#[test]
fn attenuation_uses_integer_q8_interpolation() {
    let curve = CurveQ8 {
        interpolation: Interpolation::Linear,
        points: vec![
            CurvePointQ8 {
                distance_mm: 0,
                value_q8: 0,
            },
            CurvePointQ8 {
                distance_mm: 1000,
                value_q8: -2560,
            },
        ],
    };
    curve.validate().unwrap();
    assert_eq!(curve.evaluate(500), -1280);
    assert_eq!(curve.evaluate(1500), -2560);
    assert_eq!(distance_mm([0.0, 0.0, 0.0], [3.0, 4.0, 0.0]), 5000);
}

#[test]
fn property_registry_and_profile_precedence() {
    let registry = PropertyRegistry::core();
    assert_eq!(registry.iter().count(), 20);
    let mut project = BTreeMap::new();
    project.insert(PropertyId::GAIN_DB, PropertyValue::F32(-2.0));
    let mut object = BTreeMap::new();
    object.insert(PropertyId::GAIN_DB, PropertyValue::F32(-6.0));
    let mut profile = BTreeMap::new();
    profile.insert(PropertyId::GAIN_DB, PropertyValue::F32(-20.0));
    assert_eq!(
        resolve_static(
            PropertyId::GAIN_DB,
            &StaticPropertyLayers {
                project: Some(&project),
                folders_root_to_leaf: vec![],
                object: Some(&object),
                profile: Some(&profile)
            },
            registry
        )
        .unwrap(),
        PropertyValue::F32(-6.0)
    );
}

fn runtime_program() -> (Program, Vec<PcmMedia>, ResourceId) {
    let event_id = rid(20);
    let bus_id = rid(21);
    let media_id = rid(22);
    let mut props = BTreeMap::new();
    props.insert(PropertyId::GAIN_DB, PropertyValue::F32(0.0));
    props.insert(PropertyId::PRIORITY, PropertyValue::U32(50));
    let program = Program {
        property_sets: vec![BTreeMap::new(), props],
        nodes: vec![Node {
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
        }],
        events: vec![EventDefinition {
            resource_id: event_id,
            name: "Tone".into(),
            root: NodeIndex(0),
            categories: vec![],
            output_bus: BusIndex(0),
            property_set: PropertySetIndex(0),
            flags: 0,
        }],
        buses: vec![BusDefinition {
            resource_id: bus_id,
            name: "Master".into(),
            parent: BusIndex::INVALID,
            property_set: PropertySetIndex(0),
            dsp_graph: DspGraphIndex::INVALID,
            sends: vec![],
            is_master: true,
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
    (program, media, event_id)
}

#[test]
fn runtime_prepared_start_and_pull_render() {
    let mut config = RuntimeConfig::default();
    config.max_event_instances = 4;
    config.max_snapshot_instances = 2;
    config.max_bank_handles = 2;
    config.critical_callback_capacity = 8;
    let mut runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let (program, media, event) = runtime_program();
    let bank = control.mount_program(rid(30), 0, program, media).unwrap();
    let instance = control.event_create(bank, event).unwrap();
    control.event_start(instance).unwrap();
    let mut out = vec![0.0; 8];
    runtime.render(4, &mut out).unwrap();
    assert_eq!(out, [0.25, 0.25, 0.5, 0.5, -0.25, -0.25, -0.5, -0.5]);
    let mut callbacks = Vec::new();
    control.dispatch_callbacks(|c| callbacks.push((c.callback_type, c.runtime_sample_time)));
    assert!(callbacks.contains(&(CallbackType::EventStarted, 0)));
    assert!(callbacks.contains(&(CallbackType::EventFinished, 4)));
}

#[test]
fn reference_player_opens_self_playable_bank_and_controls_transport() {
    use auralia::{
        artifact::build_bank,
        compiler::CompileOutput,
        player::ReferencePlayer,
        project::{BuildConfig, ProjectManifest, ProjectSection, RootConfig, StudioConfig},
    };

    let (mut program, media, event) = runtime_program();
    program.presentation_metadata.title = "Reference Track".into();
    program.presentation_metadata.author = "Auralia".into();
    program.presentation_metadata.description = "Player fixture".into();
    program.presentation_metadata.duration_hint = Some(TimeTick(83_333));
    let compiled = CompileOutput {
        program,
        media,
        plugin_modules: vec![],
        source_spans: BTreeMap::new(),
        diagnostics: vec![],
        banks: vec![],
        midi_streams: vec![],
    };
    let project = ProjectManifest {
        project: ProjectSection {
            name: "Fallback title".into(),
            namespace: "01900000-0000-7000-8000-000000000030".into(),
            language: "0.4".into(),
            authoring_sample_rate: 48_000,
        },
        source_roots: vec![],
        media_roots: vec![],
        sources: RootConfig::default(),
        media: RootConfig::default(),
        plugins: RootConfig::default(),
        build: BuildConfig::default(),
        profile: BTreeMap::new(),
        studio: StudioConfig::default(),
    };
    let bytes = build_bank(&compiled, &project, [3; 32], "release", "native").unwrap();
    let mut config = RuntimeConfig::default();
    config.max_bank_handles = 1;
    config.max_event_instances = 4;
    config.max_snapshot_instances = 1;
    config.critical_callback_capacity = 8;
    let mut player = ReferencePlayer::open_memory(bytes.into(), config).unwrap();
    assert_eq!(player.metadata().title, "Reference Track");
    assert_eq!(player.metadata().author, "Auralia");
    assert_eq!(player.selected_entry(), event);
    assert_eq!(player.exports().len(), 1);
    assert_eq!(player.duration_hint().unwrap(), Some(TimeTick(83_333)));

    player.set_volume(0.5).unwrap();
    player.play().unwrap();
    let mut output = [0.0_f32; 4];
    player.render(2, &mut output).unwrap();
    assert_eq!(output, [0.125, 0.125, 0.25, 0.25]);
    let before_pause = player.position().unwrap();
    player.pause(true).unwrap();
    player.render(1, &mut output[..2]).unwrap();
    assert_eq!(&output[..2], &[0.0, 0.0]);
    assert_eq!(player.position().unwrap(), before_pause);
    player.seek(TimeTick(0)).unwrap();
    player.pause(false).unwrap();
    player.set_loop_enabled(true);
    player.render(4, &mut [0.0; 8]).unwrap();
    assert!(player.loop_enabled());
    player.render(1, &mut output[..2]).unwrap();
    assert_eq!(&output[..2], &[0.125, 0.125]);
    assert!(
        player
            .drain_callbacks()
            .any(|record| record.callback_type == CallbackType::EventFinished)
    );
    player.stop().unwrap();
}

#[test]
fn live_tuning_changes_an_already_playing_loop_on_the_next_block() {
    let mut config = RuntimeConfig::default();
    config.max_event_instances = 2;
    config.max_snapshot_instances = 1;
    config.max_bank_handles = 1;
    config.critical_callback_capacity = 8;
    let mut runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let (mut program, media, event) = runtime_program();
    program.property_sets[1].insert(PropertyId::GAIN_DB, PropertyValue::F32(-3.0));
    let NodePayload::AudioSource {
        loop_start,
        loop_end,
        ..
    } = &mut program.nodes[0].payload
    else {
        unreachable!()
    };
    *loop_start = Some(0);
    *loop_end = Some(4);
    program.media[0].loop_start = Some(0);
    program.media[0].loop_end = Some(4);
    let bank = control.mount_program(rid(31), 0, program, media).unwrap();
    control.event_play(bank, event).unwrap();

    let mut output = [0.0_f32; 8];
    runtime.render(4, &mut output).unwrap();
    let static_gain = 10.0_f32.powf(-3.0 / 20.0);
    for (actual, source) in output
        .iter()
        .zip([0.25, 0.25, 0.5, 0.5, -0.25, -0.25, -0.5, -0.5])
    {
        assert!((*actual - source * static_gain).abs() < 1e-6);
    }

    control
        .set_live_tuning(rid(2), PropertyId::GAIN_DB, -6.0)
        .unwrap();
    runtime.render(4, &mut output).unwrap();
    let gain = 10.0_f32.powf(-6.0 / 20.0);
    for (actual, source) in output
        .iter()
        .zip([0.25, 0.25, 0.5, 0.5, -0.25, -0.25, -0.5, -0.5])
    {
        assert!(
            (*actual - source * gain).abs() < 1e-6,
            "actual={actual} expected={}",
            source * gain
        );
    }
    assert!(
        control
            .set_live_tuning(rid(2), PropertyId::GAIN_DB, f32::NAN)
            .is_err()
    );
}

#[test]
fn pitch_semitone_changes_pcm_cursor_rate() {
    let mut config = RuntimeConfig::default();
    config.max_event_instances = 2;
    config.max_snapshot_instances = 1;
    config.max_bank_handles = 1;
    config.critical_callback_capacity = 4;
    let mut runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let (mut program, media, event) = runtime_program();
    program.property_sets[1].insert(PropertyId::PITCH_SEMITONE, PropertyValue::F32(12.0));
    let bank = control.mount_program(rid(32), 0, program, media).unwrap();
    control.event_play(bank, event).unwrap();
    let mut output = [0.0_f32; 4];
    runtime.render(2, &mut output).unwrap();
    assert_eq!(output, [0.25, 0.25, -0.25, -0.25]);
}

#[test]
fn core_property_binding_updates_active_voice() {
    let mut config = RuntimeConfig::default();
    config.max_event_instances = 2;
    config.max_snapshot_instances = 1;
    config.max_bank_handles = 1;
    config.critical_callback_capacity = 4;
    let mut runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let (mut program, media, event) = runtime_program();
    let parameter = rid(33);
    program.controls.push(ControlDefinition {
        resource_id: parameter,
        name: "Level".into(),
        kind: ControlKind::Parameter,
        value_type: ControlValueType::F32,
        default: ControlValue::F32(0.5),
        min: Some(0.0),
        max: Some(1.0),
        enum_values: vec![],
        flags: 0,
    });
    program.bindings.push(BindingDefinition {
        source: parameter,
        target_resource: rid(2),
        target_kind: BindingTargetKind::CoreProperty,
        property_or_parameter_id: u32::from(PropertyId::GAIN_DB.0),
        interpolation: BindingInterpolation::Linear,
        points: vec![
            BindingPoint {
                input: 0.0,
                output: -12.0,
            },
            BindingPoint {
                input: 1.0,
                output: 0.0,
            },
        ],
        rate: BindingRate::Block,
    });
    let bank = control.mount_program(rid(34), 0, program, media).unwrap();
    let instance = control.event_play(bank, event).unwrap();
    let mut output = [0.0_f32; 4];
    runtime.render(2, &mut output).unwrap();
    let half = 10.0_f32.powf(-6.0 / 20.0);
    assert!((output[0] - 0.25 * half).abs() < 1e-6);
    assert!((output[2] - 0.5 * half).abs() < 1e-6);
    control
        .event_set_parameter(instance, parameter, 1.0)
        .unwrap();
    runtime.render(2, &mut output).unwrap();
    assert_eq!(output, [-0.25, -0.25, -0.5, -0.5]);
}

#[test]
fn queue_full_start_leaves_event_prepared_and_retryable() {
    let mut config = RuntimeConfig::default();
    config.command_queue_capacity = 1024;
    config.max_snapshot_instances = 1;
    let mut runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let (mut program, media, event) = runtime_program();
    let snapshot = rid(111);
    program.snapshots.push(SnapshotDefinition {
        resource_id: snapshot,
        name: "StartSnapshot".into(),
        priority: 0,
        singleton: false,
        modifiers: vec![],
    });
    program.timelines.push(Timeline {
        resource_id: rid(112),
        items: vec![
            TimelineItem {
                start: TimeTick(0),
                duration: TimeTick(0),
                track: 0,
                kind: TimelineItemKind::Play(NodeIndex(0)),
                insertion_serial: 1,
            },
            TimelineItem {
                start: TimeTick(0),
                duration: TimeTick(0),
                track: 0,
                kind: TimelineItemKind::Action(Action::ApplySnapshot {
                    target: snapshot,
                    weight: 1.0,
                    fade: TimeTick(0),
                }),
                insertion_serial: 2,
            },
        ],
        tempo: vec![],
        flags: 0,
    });
    program.nodes.push(Node {
        kind: NodeKind::Timeline,
        flags: 0,
        resource_index: ResourceIndex::INVALID,
        stable_identity: [112; 16],
        property_set: PropertySetIndex(0),
        payload: NodePayload::Timeline {
            timeline: auralia::ids::TimelineIndex(0),
        },
    });
    program.events[0].root = NodeIndex(1);
    let bank = control.mount_program(rid(32), 0, program, media).unwrap();
    let instance = control.event_create(bank, event).unwrap();
    for index in 0..1023_u32 {
        control
            .set_category_gain(rid(100 + (index % 155) as u8), index as f32)
            .unwrap();
    }

    assert!(matches!(
        control.event_start(instance),
        Err(auralia::AuraliaError::QueueFull)
    ));
    control
        .event_set_user_data(instance, 0xCAFE)
        .expect("QUEUE_FULL must preserve Prepared state");

    runtime.render(1, &mut [0.0; 2]).unwrap();
    control.event_start(instance).unwrap();
    runtime.render(4, &mut [0.0; 8]).unwrap();
    let mut saw_finished = false;
    control.dispatch_callbacks(|record| {
        if record.callback_type == CallbackType::EventFinished {
            assert_eq!(record.user_data, 0xCAFE);
            saw_finished = true;
        }
    });
    assert!(saw_finished);
}

#[test]
fn scatter_enforces_max_simultaneous_logical_voices() {
    let (mut program, media, event) = runtime_program();
    program.nodes.push(Node {
        kind: NodeKind::Layer,
        flags: 0,
        resource_index: ResourceIndex::INVALID,
        stable_identity: [3; 16],
        property_set: PropertySetIndex(0),
        payload: NodePayload::Layer {
            children: vec![NodeIndex(0), NodeIndex(0), NodeIndex(0)],
        },
    });
    program.nodes.push(Node {
        kind: NodeKind::Scatter,
        flags: 0,
        resource_index: ResourceIndex::INVALID,
        stable_identity: [4; 16],
        property_set: PropertySetIndex(0),
        payload: NodePayload::Scatter {
            source: NodeIndex(1),
            max_simultaneous: 2,
        },
    });
    program.events[0].root = NodeIndex(2);

    let mut runtime = Runtime::new(RuntimeConfig::default()).unwrap();
    let control = runtime.control();
    let bank = control.mount_program(rid(31), 0, program, media).unwrap();
    let instance = control.event_play(bank, event).unwrap();
    let mut out = [0.0_f32; 8];
    runtime.render(4, &mut out).unwrap();
    assert_eq!(out, [0.5, 0.5, 1.0, 1.0, -0.5, -0.5, -1.0, -1.0]);
    assert_eq!(
        control.event_get_state(instance).unwrap(),
        EventState::Finished
    );
}

#[test]
fn more_than_five_hundred_logical_voices_obey_physical_budget() {
    let (mut program, media, event) = runtime_program();
    program.nodes.push(Node {
        kind: NodeKind::Layer,
        flags: 0,
        resource_index: ResourceIndex::INVALID,
        stable_identity: [35; 16],
        property_set: PropertySetIndex(0),
        payload: NodePayload::Layer {
            children: vec![NodeIndex(0); 501],
        },
    });
    program.events[0].root = NodeIndex(1);
    let mut config = RuntimeConfig::default();
    config.max_event_instances = 2;
    config.max_logical_voices = 600;
    config.max_physical_voices = 32;
    config.max_snapshot_instances = 1;
    config.max_bank_handles = 1;
    config.critical_callback_capacity = 4;
    config.profiler_queue_capacity = 600;
    let mut runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let bank = control.mount_program(rid(35), 0, program, media).unwrap();
    control.event_play(bank, event).unwrap();
    let mut output = [0.0_f32; 8];
    runtime.render(4, &mut output).unwrap();
    assert!(output.iter().all(|sample| sample.is_finite()));
    assert_eq!(
        std::iter::from_fn(|| control.pop_voice_decision()).count(),
        501 - 32
    );
}

#[test]
fn spatial_transform_pans_and_attenuates_once() {
    let (mut program, media, event) = runtime_program();
    let attenuation_id = rid(29);
    let mut event_properties = BTreeMap::new();
    event_properties.insert(
        PropertyId::SPATIAL_MODE,
        PropertyValue::Enum("ThreeD".into()),
    );
    event_properties.insert(
        PropertyId::ATTENUATION_RESOURCE,
        PropertyValue::ResourceId(attenuation_id),
    );
    program.property_sets.push(event_properties);
    program.events[0].property_set = PropertySetIndex(2);
    program.attenuation.push(AttenuationRecord {
        resource_id: attenuation_id,
        min_distance_mm: 0,
        max_distance_mm: 1_000,
        gain: CurveQ8 {
            interpolation: Interpolation::Linear,
            points: vec![
                CurvePointQ8 {
                    distance_mm: 0,
                    value_q8: 0,
                },
                CurvePointQ8 {
                    distance_mm: 1_000,
                    value_q8: -6 * 256,
                },
            ],
        },
        lpf_hz: None,
        hpf_hz: None,
        spread: None,
        reverb_send_q8: None,
        priority_offset: None,
        cone: None,
    });
    let mut config = RuntimeConfig::default();
    config.max_event_instances = 2;
    config.max_snapshot_instances = 1;
    config.max_bank_handles = 1;
    config.critical_callback_capacity = 4;
    let mut runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let bank = control.mount_program(rid(28), 0, program, media).unwrap();
    let instance = control.event_create(bank, event).unwrap();
    control
        .event_set_spatial(
            instance,
            SpatialTransform {
                position: [1.0, 0.0, 0.0],
                orientation: [0.0, 0.0, 0.0, 1.0],
            },
        )
        .unwrap();
    control.event_start(instance).unwrap();
    let mut output = [0.0_f32; 2];
    runtime.render(1, &mut output).unwrap();
    let expected_right = 0.25 * 10.0_f32.powf(-6.0 / 20.0) * 2.0_f32.sqrt();
    assert!(output[0].abs() < 1e-6);
    assert!((output[1] - expected_right).abs() < 1e-6);
}

#[test]
fn event_gain_is_inherited_by_playable_leaf() {
    let (mut program, media, event) = runtime_program();
    program.property_sets.push(BTreeMap::from([(
        PropertyId::GAIN_DB,
        PropertyValue::F32(-6.0),
    )]));
    program.events[0].property_set = PropertySetIndex(2);
    let mut runtime = Runtime::new(RuntimeConfig::default()).unwrap();
    let control = runtime.control();
    let bank = control.mount_program(rid(33), 0, program, media).unwrap();
    control.event_play(bank, event).unwrap();
    let mut output = [0.0_f32; 2];
    runtime.render(1, &mut output).unwrap();
    let expected = 0.25 * 10.0_f32.powf(-6.0 / 20.0);
    assert!((output[0] - expected).abs() < 1e-6);
    assert!((output[1] - expected).abs() < 1e-6);
}

#[test]
fn locale_is_captured_per_instance_and_resolves_media() {
    let (mut program, mut media, event) = runtime_program();
    let original = program.media[0].resource_id;
    let localized = rid(31);
    let mut localized_descriptor = program.media[0].clone();
    localized_descriptor.resource_id = localized;
    program.media.push(localized_descriptor);
    media.push(PcmMedia {
        resource_id: localized,
        sample_rate: 48_000,
        channels: 1,
        frames: Arc::from([0.75, 0.75, 0.75, 0.75]),
    });
    program.localization.push(LocalizationDefinition {
        resource_id: rid(32),
        locale: "ja".into(),
        entries: vec![(original, localized)],
        fallback: Some("en".into()),
    });
    let mut config = RuntimeConfig::default();
    config.max_event_instances = 4;
    config.max_snapshot_instances = 1;
    config.max_bank_handles = 1;
    config.critical_callback_capacity = 8;
    let mut runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let bank = control.mount_program(rid(33), 0, program, media).unwrap();
    let english = control.event_create(bank, event).unwrap();
    control.set_locale("ja").unwrap();
    let japanese = control.event_create(bank, event).unwrap();
    control.event_start(english).unwrap();
    control.event_start(japanese).unwrap();
    let mut output = [0.0_f32; 2];
    runtime.render(1, &mut output).unwrap();
    assert_eq!(output, [1.0, 1.0]);
    assert_eq!(control.event_get_locale(english).unwrap().as_ref(), "en");
    assert_eq!(control.event_get_locale(japanese).unwrap().as_ref(), "ja");
}

#[test]
fn mixer_dsp_and_sends_follow_graph_order() {
    let (mut program, media, event_id) = runtime_program();
    let source_id = rid(23);
    let auxiliary_id = rid(24);
    program.dsp_graphs = vec![DspGraph {
        processors: vec![DspProcessor::Builtin(BuiltinDsp::Gain { gain_db: -6.0 })],
    }];
    program.buses[0].resource_id = rid(250);
    program.buses.push(BusDefinition {
        resource_id: source_id,
        name: "Source".into(),
        parent: BusIndex(0),
        property_set: PropertySetIndex(0),
        dsp_graph: DspGraphIndex(0),
        sends: vec![Send {
            target: BusIndex(2),
            kind: SendKind::PostFader,
            gain_db: 0.0,
        }],
        is_master: false,
    });
    program.buses.push(BusDefinition {
        resource_id: auxiliary_id,
        name: "Auxiliary".into(),
        parent: BusIndex(0),
        property_set: PropertySetIndex(0),
        dsp_graph: DspGraphIndex::INVALID,
        sends: vec![],
        is_master: false,
    });
    program.events[0].output_bus = BusIndex(1);
    let mut config = RuntimeConfig::default();
    config.max_event_instances = 4;
    config.max_snapshot_instances = 2;
    config.max_bank_handles = 2;
    config.critical_callback_capacity = 8;
    let mut runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let bank = control.mount_program(rid(33), 0, program, media).unwrap();
    control.event_play(bank, event_id).unwrap();
    let mut output = [0.0; 8];
    runtime.render(4, &mut output).unwrap();
    let expected_gain = 2.0 * 10.0_f32.powf(-6.0 / 20.0);
    assert!((output[0] - 0.25 * expected_gain).abs() < 1.0e-6);
    assert!((output[2] - 0.5 * expected_gain).abs() < 1.0e-6);
}

#[test]
fn bank_integrated_wasm_audio_effect_processes_and_faults_to_bypass() {
    let (mut program, media, event_id) = runtime_program();
    let plugin_id = rid(186);
    let module_id = rid(187);
    program.plugins.push(PluginManifest {
        resource_id: plugin_id,
        name: "HalfGain".into(),
        module: module_id,
        kind: PluginKind::AudioEffect,
        initial_latency_samples: 0,
        max_tail_samples: 0,
        abi: PluginAbi::AuraliaV1,
        parameters: vec![],
    });
    program.dsp_graphs = vec![DspGraph {
        processors: vec![DspProcessor::Plugin(plugin_id)],
    }];
    program.buses[0].dsp_graph = DspGraphIndex(0);
    let wasm = bank_wasm_plugin(
        1,
        2,
        2,
        r#"
        (local $i i32)
        block $done
          loop $left
            local.get $i local.get 1 i32.const 2 i32.mul i32.ge_u br_if $done
            local.get $i local.get 1 i32.ge_u br_if $done
            i32.const 256 local.get $i i32.const 4 i32.mul i32.add
            i32.const 128 local.get $i i32.const 4 i32.mul i32.add f32.load
            f32.const 0.5 f32.mul f32.store
            local.get $i i32.const 1 i32.add local.set $i
            br $left
          end
        end
        i32.const 0 local.set $i
        block $right_done
          loop $right
            local.get $i local.get 1 i32.ge_u br_if $right_done
            i32.const 288 local.get $i i32.const 4 i32.mul i32.add
            i32.const 160 local.get $i i32.const 4 i32.mul i32.add f32.load
            f32.const 0.5 f32.mul f32.store
            local.get $i i32.const 1 i32.add local.set $i
            br $right
          end
        end
        i32.const 640 i32.const 0 i32.store
        i32.const 0"#,
    );
    let mut config = RuntimeConfig::default();
    config.max_block_frames = 8;
    config.max_event_instances = 2;
    config.max_logical_voices = 2;
    config.max_physical_voices = 2;
    config.max_snapshot_instances = 1;
    config.max_bank_handles = 1;
    config.max_mixer_buses = 1;
    config.critical_callback_capacity = 4;
    let mut runtime = Runtime::new(config.clone()).unwrap();
    let control = runtime.control();
    let bank = control
        .mount_program_with_plugins(
            rid(185),
            0,
            program.clone(),
            media.clone(),
            vec![PluginModule {
                resource_id: module_id,
                bytes: wasm.into(),
            }],
        )
        .unwrap();
    control.event_play(bank, event_id).unwrap();
    let mut output = [0.0_f32; 8];
    runtime.render(4, &mut output).unwrap();
    assert_eq!(
        output,
        [0.125, 0.125, 0.25, 0.25, -0.125, -0.125, -0.25, -0.25]
    );

    let trap = bank_wasm_plugin(1, 2, 2, "unreachable");
    let mut fault_runtime = Runtime::new(config).unwrap();
    let fault_control = fault_runtime.control();
    let fault_bank = fault_control
        .mount_program_with_plugins(
            rid(188),
            0,
            program,
            media,
            vec![PluginModule {
                resource_id: module_id,
                bytes: trap.into(),
            }],
        )
        .unwrap();
    fault_control.event_play(fault_bank, event_id).unwrap();
    let mut bypass = [0.0_f32; 8];
    fault_runtime.render(4, &mut bypass).unwrap();
    assert_eq!(bypass, [0.25, 0.25, 0.5, 0.5, -0.25, -0.25, -0.5, -0.5]);
    let diagnostics: Vec<_> = std::iter::from_fn(|| fault_control.pop_diagnostic()).collect();
    assert_eq!(
        diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.code == 0x5401)
            .count(),
        1
    );
    fault_control.debug_reset_faulted_plugin(plugin_id).unwrap();
    fault_control.event_play(fault_bank, event_id).unwrap();
    fault_runtime.render(4, &mut bypass).unwrap();
    assert_eq!(
        std::iter::from_fn(|| fault_control.pop_diagnostic())
            .filter(|diagnostic| diagnostic.code == 0x5401)
            .count(),
        1,
        "reset must recreate the faulted effect at a block boundary"
    );
}

#[test]
fn plugin_manifest_and_wasm_module_roundtrip_through_bank() {
    use auralia::{
        artifact::{build_bank, load_bank},
        compiler::CompileOutput,
        project::ProjectManifest,
    };
    let (mut program, media, event_id) = runtime_program();
    let plugin_id = rid(206);
    let module_id = rid(207);
    let control_id = rid(208);
    let snapshot_id = rid(210);
    let parameter_id = 1025;
    program.plugins.push(PluginManifest {
        resource_id: plugin_id,
        name: "BankHalfGain".into(),
        module: module_id,
        kind: PluginKind::AudioEffect,
        initial_latency_samples: 0,
        max_tail_samples: 0,
        abi: PluginAbi::AuraliaV1,
        parameters: vec![PluginParameter {
            parameter_id,
            symbol_name: "gain".into(),
            display_name: "Gain".into(),
            value_type: ControlValueType::F32,
            default: ControlValue::F32(0.5),
            min: Some(ControlValue::F32(0.0)),
            max: Some(ControlValue::F32(1.0)),
            enum_values: vec![],
            unit_text: String::new(),
            flags: 0,
        }],
    });
    program.controls.push(ControlDefinition {
        resource_id: control_id,
        name: "EffectGain".into(),
        kind: ControlKind::Parameter,
        value_type: ControlValueType::F32,
        default: ControlValue::F32(0.5),
        min: Some(0.0),
        max: Some(1.0),
        enum_values: vec![],
        flags: 0,
    });
    program.bindings.push(BindingDefinition {
        source: control_id,
        target_resource: plugin_id,
        target_kind: BindingTargetKind::PluginParameter,
        property_or_parameter_id: parameter_id,
        interpolation: BindingInterpolation::Linear,
        points: vec![
            BindingPoint {
                input: 0.0,
                output: 0.0,
            },
            BindingPoint {
                input: 1.0,
                output: 1.0,
            },
        ],
        rate: BindingRate::Block,
    });
    program.snapshots.push(SnapshotDefinition {
        resource_id: snapshot_id,
        name: "EffectBoost".into(),
        priority: 0,
        singleton: true,
        modifiers: vec![SnapshotTarget {
            resource_id: plugin_id,
            property_or_parameter_id: parameter_id,
            modifier: SnapshotModifier::LerpTo(0.75),
        }],
    });
    program.dsp_graphs = vec![DspGraph {
        processors: vec![DspProcessor::Plugin(plugin_id)],
    }];
    program.buses[0].dsp_graph = DspGraphIndex(0);
    let wasm = bank_wasm_plugin(
        1,
        2,
        2,
        r#"
        (local $i i32)
        local.get 2
        if
          i32.const 1024 i32.const 400 f32.load f32.store
        end
        block $done
          loop $copy
            local.get $i local.get 1 i32.ge_u br_if $done
            i32.const 256 local.get $i i32.const 4 i32.mul i32.add
            i32.const 128 local.get $i i32.const 4 i32.mul i32.add f32.load i32.const 1024 f32.load f32.mul f32.store
            i32.const 288 local.get $i i32.const 4 i32.mul i32.add
            i32.const 160 local.get $i i32.const 4 i32.mul i32.add f32.load i32.const 1024 f32.load f32.mul f32.store
            local.get $i i32.const 1 i32.add local.set $i
            br $copy
          end
        end
        i32.const 640 i32.const 0 i32.store
        i32.const 0"#,
    );
    let compiled = CompileOutput {
        program,
        media,
        plugin_modules: vec![PluginModule {
            resource_id: module_id,
            bytes: wasm.clone().into(),
        }],
        source_spans: BTreeMap::new(),
        diagnostics: vec![],
        banks: vec![],
        midi_streams: vec![],
    };
    let project: ProjectManifest = toml::from_str(
        r#"source_roots=["audio"]
media_roots=["media"]
[project]
name="PluginFixture"
namespace="01900000-0000-7000-8000-000000000001"
language="0.4"
authoring_sample_rate=48000
"#,
    )
    .unwrap();
    let bytes = build_bank(&compiled, &project, [9; 32], "debug", "test").unwrap();
    let bank = Bank::parse(bytes.into(), &core_supported_features()).unwrap();
    assert!(bank.manifest.required_features.contains(&4));
    assert!(
        bank.entries
            .iter()
            .any(|entry| entry.resource_type == ResourceType::PluginManifest)
    );
    assert!(
        bank.entries
            .iter()
            .any(|entry| entry.resource_type == ResourceType::WasmModule)
    );
    let loaded = load_bank(&bank).unwrap();
    assert_eq!(loaded.plugin_modules.len(), 1);
    assert_eq!(loaded.plugin_modules[0].bytes.as_ref(), wasm.as_slice());
    assert_eq!(loaded.program.bindings.len(), 1);
    assert_eq!(loaded.program.bindings[0].source, control_id);
    assert_eq!(
        loaded.program.bindings[0].property_or_parameter_id,
        parameter_id
    );

    let mut config = RuntimeConfig::default();
    config.max_block_frames = 8;
    config.max_event_instances = 2;
    config.max_logical_voices = 2;
    config.max_physical_voices = 2;
    config.max_snapshot_instances = 1;
    config.max_bank_handles = 1;
    config.max_mixer_buses = 1;
    config.critical_callback_capacity = 4;
    let mut runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let mounted = control
        .mount_program_with_plugins(
            loaded.logical_bank_id,
            0,
            loaded.program,
            loaded.media,
            loaded.plugin_modules,
        )
        .unwrap();
    control.event_play(mounted, event_id).unwrap();
    let mut output = [0.0_f32; 8];
    runtime.render(4, &mut output).unwrap();
    assert_eq!(
        output,
        [0.125, 0.125, 0.25, 0.25, -0.125, -0.125, -0.25, -0.25]
    );
    control
        .snapshot_apply(mounted, snapshot_id, 1.0, TimeTick(0))
        .unwrap();
    control.event_play(mounted, event_id).unwrap();
    runtime.render(4, &mut output).unwrap();
    assert_eq!(
        output,
        [
            0.1875, 0.1875, 0.375, 0.375, -0.1875, -0.1875, -0.375, -0.375
        ]
    );
}

#[test]
fn wasm_instrument_consumes_external_event_stream_and_generator_emits_audio() {
    let (mut instrument_program, media, event_id) = runtime_program();
    let instrument_id = rid(189);
    let instrument_module_id = rid(190);
    instrument_program.plugins.push(PluginManifest {
        resource_id: instrument_id,
        name: "PulseInstrument".into(),
        module: instrument_module_id,
        kind: PluginKind::Instrument,
        initial_latency_samples: 0,
        max_tail_samples: 8,
        abi: PluginAbi::AuraliaV1,
        parameters: vec![],
    });
    instrument_program.nodes[0] = Node {
        kind: NodeKind::Instrument,
        flags: 0,
        resource_index: ResourceIndex::INVALID,
        stable_identity: [189; 16],
        property_set: PropertySetIndex(1),
        payload: NodePayload::Instrument {
            plugin: instrument_id,
        },
    };
    let instrument_wasm = bank_wasm_plugin(
        2,
        0,
        2,
        r#"
        local.get 2
        if
          i32.const 256 i32.const 388 i32.load i32.const 4 i32.mul i32.add f32.const 0.75 f32.store
          i32.const 288 i32.const 388 i32.load i32.const 4 i32.mul i32.add f32.const 0.75 f32.store
        end
        i32.const 640 i32.const 0 i32.store
        i32.const 2"#,
    );
    let mut config = RuntimeConfig::default();
    config.max_block_frames = 8;
    config.max_event_instances = 2;
    config.max_logical_voices = 2;
    config.max_physical_voices = 2;
    config.max_snapshot_instances = 1;
    config.max_bank_handles = 1;
    config.max_mixer_buses = 1;
    config.critical_callback_capacity = 4;
    let mut runtime = Runtime::new(config.clone()).unwrap();
    let control = runtime.control();
    let bank = control
        .mount_program_with_plugins(
            rid(191),
            0,
            instrument_program,
            media.clone(),
            vec![PluginModule {
                resource_id: instrument_module_id,
                bytes: instrument_wasm.into(),
            }],
        )
        .unwrap();
    let stream = control.external_source_create_event_stream(8, 0).unwrap();
    control
        .external_event_stream_enqueue(
            stream,
            ExternalEventTimeDomain::RuntimeSampleTime,
            0,
            4,
            &[WasmEvent {
                event_type: 1,
                sample_offset: 2,
                note_or_target_id: 60,
                value0: 1.0,
                ..WasmEvent::default()
            }],
        )
        .unwrap();
    let instance = control.event_create(bank, event_id).unwrap();
    control
        .event_bind_external(instance, rid(192), stream)
        .unwrap();
    control.event_start(instance).unwrap();
    let mut output = [0.0_f32; 8];
    runtime.render(4, &mut output).unwrap();
    assert_eq!(output, [0.0, 0.0, 0.0, 0.0, 0.75, 0.75, 0.0, 0.0]);

    let (mut generator_program, generator_media, generator_event) = runtime_program();
    let generator_id = rid(193);
    let generator_module_id = rid(194);
    generator_program.plugins.push(PluginManifest {
        resource_id: generator_id,
        name: "ConstantGenerator".into(),
        module: generator_module_id,
        kind: PluginKind::AudioGenerator,
        initial_latency_samples: 0,
        max_tail_samples: 8,
        abi: PluginAbi::AuraliaV1,
        parameters: vec![],
    });
    generator_program.nodes[0] = Node {
        kind: NodeKind::Generator,
        flags: 0,
        resource_index: ResourceIndex::INVALID,
        stable_identity: [193; 16],
        property_set: PropertySetIndex(1),
        payload: NodePayload::Generator {
            plugin: generator_id,
        },
    };
    let generator_wasm = bank_wasm_plugin(
        3,
        0,
        2,
        r#"
        (local $i i32)
        block $left_done
          loop $left
            local.get $i local.get 1 i32.ge_u br_if $left_done
            i32.const 256 local.get $i i32.const 4 i32.mul i32.add f32.const 0.25 f32.store
            i32.const 288 local.get $i i32.const 4 i32.mul i32.add f32.const 0.25 f32.store
            local.get $i i32.const 1 i32.add local.set $i
            br $left
          end
        end
        i32.const 640 i32.const 0 i32.store
        i32.const 2"#,
    );
    let mut generator_runtime = Runtime::new(config).unwrap();
    let generator_control = generator_runtime.control();
    let generator_bank = generator_control
        .mount_program_with_plugins(
            rid(195),
            0,
            generator_program,
            generator_media,
            vec![PluginModule {
                resource_id: generator_module_id,
                bytes: generator_wasm.into(),
            }],
        )
        .unwrap();
    generator_control
        .event_play(generator_bank, generator_event)
        .unwrap();
    let mut generated = [0.0_f32; 8];
    generator_runtime.render(4, &mut generated).unwrap();
    assert_eq!(generated, [0.25; 8]);
}

#[test]
fn wasm_event_stream_uses_normative_same_sample_order() {
    let (mut program, media, event_id) = runtime_program();
    let plugin_id = rid(211);
    let module_id = rid(212);
    program.plugins.push(PluginManifest {
        resource_id: plugin_id,
        name: "OrderingProbe".into(),
        module: module_id,
        kind: PluginKind::Instrument,
        initial_latency_samples: 0,
        max_tail_samples: 8,
        abi: PluginAbi::AuraliaV1,
        parameters: vec![],
    });
    program.nodes[0] = Node {
        kind: NodeKind::Instrument,
        flags: 0,
        resource_index: ResourceIndex::INVALID,
        stable_identity: [211; 16],
        property_set: PropertySetIndex(1),
        payload: NodePayload::Instrument { plugin: plugin_id },
    };
    let wasm = bank_wasm_plugin(
        2,
        0,
        2,
        r#"
        local.get 2 i32.const 2 i32.ge_u
        if
          i32.const 256 i32.const 384 i32.load16_u f32.convert_i32_u f32.const 0.1 f32.mul f32.store
          i32.const 260 i32.const 416 i32.load16_u f32.convert_i32_u f32.const 0.1 f32.mul f32.store
          i32.const 288 i32.const 384 i32.load16_u f32.convert_i32_u f32.const 0.1 f32.mul f32.store
          i32.const 292 i32.const 416 i32.load16_u f32.convert_i32_u f32.const 0.1 f32.mul f32.store
        end
        i32.const 640 i32.const 0 i32.store
        i32.const 0"#,
    );
    let mut config = RuntimeConfig::default();
    config.max_block_frames = 8;
    config.max_event_instances = 2;
    config.max_logical_voices = 2;
    config.max_physical_voices = 2;
    config.max_snapshot_instances = 1;
    config.max_bank_handles = 1;
    config.max_mixer_buses = 1;
    config.critical_callback_capacity = 4;
    let mut runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let bank = control
        .mount_program_with_plugins(
            rid(213),
            0,
            program,
            media,
            vec![PluginModule {
                resource_id: module_id,
                bytes: wasm.into(),
            }],
        )
        .unwrap();
    let stream = control.external_source_create_event_stream(4, 0).unwrap();
    assert_eq!(
        control
            .external_event_stream_enqueue(
                stream,
                ExternalEventTimeDomain::RuntimeSampleTime,
                0,
                2,
                &[
                    WasmEvent {
                        event_type: 1,
                        sample_offset: 0,
                        note_or_target_id: 60,
                        value0: 1.0,
                        ..WasmEvent::default()
                    },
                    WasmEvent {
                        event_type: 2,
                        sample_offset: 0,
                        note_or_target_id: 60,
                        ..WasmEvent::default()
                    },
                ],
            )
            .unwrap(),
        2
    );
    let instance = control.event_create(bank, event_id).unwrap();
    control
        .event_bind_external(instance, rid(214), stream)
        .unwrap();
    control.event_start(instance).unwrap();
    let mut output = [0.0_f32; 4];
    runtime.render(2, &mut output).unwrap();
    assert_eq!(output, [0.2, 0.2, 0.1, 0.1]);
}

#[test]
fn wasm_plugin_parameter_defaults_and_snapshot_share_manifest_id() {
    let (mut program, media, event_id) = runtime_program();
    let plugin_id = rid(196);
    let module_id = rid(197);
    let snapshot_id = rid(198);
    let control_id = rid(209);
    let parameter_id = 1024;
    program.plugins.push(PluginManifest {
        resource_id: plugin_id,
        name: "ParameterizedGenerator".into(),
        module: module_id,
        kind: PluginKind::AudioGenerator,
        initial_latency_samples: 0,
        max_tail_samples: 16,
        abi: PluginAbi::AuraliaV1,
        parameters: vec![PluginParameter {
            parameter_id,
            symbol_name: "level".into(),
            display_name: "Level".into(),
            value_type: ControlValueType::F32,
            default: ControlValue::F32(0.1),
            min: Some(ControlValue::F32(0.0)),
            max: Some(ControlValue::F32(1.0)),
            enum_values: vec![],
            unit_text: String::new(),
            flags: 0,
        }],
    });
    program.controls.push(ControlDefinition {
        resource_id: control_id,
        name: "GeneratorLevel".into(),
        kind: ControlKind::Parameter,
        value_type: ControlValueType::F32,
        default: ControlValue::F32(0.25),
        min: Some(0.0),
        max: Some(1.0),
        enum_values: vec![],
        flags: 0,
    });
    program.bindings.push(BindingDefinition {
        source: control_id,
        target_resource: plugin_id,
        target_kind: BindingTargetKind::PluginParameter,
        property_or_parameter_id: parameter_id,
        interpolation: BindingInterpolation::Linear,
        points: vec![
            BindingPoint {
                input: 0.0,
                output: 0.0,
            },
            BindingPoint {
                input: 1.0,
                output: 1.0,
            },
        ],
        rate: BindingRate::Block,
    });
    program.snapshots.push(SnapshotDefinition {
        resource_id: snapshot_id,
        name: "Louder".into(),
        priority: 0,
        singleton: true,
        modifiers: vec![SnapshotTarget {
            resource_id: plugin_id,
            property_or_parameter_id: parameter_id,
            modifier: SnapshotModifier::LerpTo(0.75),
        }],
    });
    program.nodes[0] = Node {
        kind: NodeKind::Generator,
        flags: 0,
        resource_index: ResourceIndex::INVALID,
        stable_identity: [196; 16],
        property_set: PropertySetIndex(1),
        payload: NodePayload::Generator { plugin: plugin_id },
    };
    let wasm = bank_wasm_plugin(
        3,
        0,
        2,
        r#"
        (local $i i32)
        (local $level f32)
        local.get 2
        if
          i32.const 400 f32.load local.set $level
        end
        block $done
          loop $fill
            local.get $i local.get 1 i32.ge_u br_if $done
            i32.const 256 local.get $i i32.const 4 i32.mul i32.add local.get $level f32.store
            i32.const 288 local.get $i i32.const 4 i32.mul i32.add local.get $level f32.store
            local.get $i i32.const 1 i32.add local.set $i
            br $fill
          end
        end
        i32.const 640 i32.const 0 i32.store
        i32.const 0"#,
    );
    let mut config = RuntimeConfig::default();
    config.max_block_frames = 8;
    config.max_event_instances = 2;
    config.max_logical_voices = 2;
    config.max_physical_voices = 2;
    config.max_snapshot_instances = 1;
    config.max_bank_handles = 1;
    config.max_mixer_buses = 1;
    config.critical_callback_capacity = 4;
    let mut runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let bank = control
        .mount_program_with_plugins(
            rid(199),
            0,
            program,
            media,
            vec![PluginModule {
                resource_id: module_id,
                bytes: wasm.into(),
            }],
        )
        .unwrap();
    let instance = control.event_play(bank, event_id).unwrap();
    let mut first = [0.0_f32; 8];
    runtime.render(4, &mut first).unwrap();
    assert_eq!(first, [0.25; 8]);

    control
        .event_set_parameter(instance, control_id, 0.5)
        .unwrap();
    let mut bound = [0.0_f32; 8];
    runtime.render(4, &mut bound).unwrap();
    assert_eq!(bound, [0.5; 8]);

    control
        .snapshot_apply(bank, snapshot_id, 1.0, TimeTick(0))
        .unwrap();
    let mut second = [0.0_f32; 8];
    runtime.render(4, &mut second).unwrap();
    assert_eq!(second, [0.75; 8]);
}

#[test]
fn wasm_event_generator_routes_output_to_instrument_in_same_block() {
    let (mut program, media, event_id) = runtime_program();
    let generator_id = rid(200);
    let generator_module = rid(201);
    let instrument_id = rid(202);
    let instrument_module = rid(203);
    program.plugins = vec![
        PluginManifest {
            resource_id: generator_id,
            name: "NoteGenerator".into(),
            module: generator_module,
            kind: PluginKind::EventGenerator,
            initial_latency_samples: 0,
            max_tail_samples: 8,
            abi: PluginAbi::AuraliaV1,
            parameters: vec![],
        },
        PluginManifest {
            resource_id: instrument_id,
            name: "NoteInstrument".into(),
            module: instrument_module,
            kind: PluginKind::Instrument,
            initial_latency_samples: 0,
            max_tail_samples: 8,
            abi: PluginAbi::AuraliaV1,
            parameters: vec![],
        },
    ];
    program.nodes = vec![
        Node {
            kind: NodeKind::Layer,
            flags: 0,
            resource_index: ResourceIndex::INVALID,
            stable_identity: [200; 16],
            property_set: PropertySetIndex(1),
            payload: NodePayload::Layer {
                children: vec![NodeIndex(1), NodeIndex(2)],
            },
        },
        Node {
            kind: NodeKind::Generator,
            flags: 0,
            resource_index: ResourceIndex::INVALID,
            stable_identity: [201; 16],
            property_set: PropertySetIndex(0),
            payload: NodePayload::Generator {
                plugin: generator_id,
            },
        },
        Node {
            kind: NodeKind::Instrument,
            flags: 0,
            resource_index: ResourceIndex::INVALID,
            stable_identity: [202; 16],
            property_set: PropertySetIndex(0),
            payload: NodePayload::Instrument {
                plugin: instrument_id,
            },
        },
    ];
    program.events[0].root = NodeIndex(0);
    let generator_wasm = bank_wasm_plugin(
        5,
        0,
        0,
        r#"
        i32.const 512 i32.const 1 i32.store16
        i32.const 516 i32.const 2 i32.store
        i32.const 520 i64.const 60 i64.store
        i32.const 640 i32.const 1 i32.store
        i32.const 2"#,
    );
    let instrument_wasm = bank_wasm_plugin(
        2,
        0,
        2,
        r#"
        local.get 2
        if
          i32.const 256 i32.const 388 i32.load i32.const 4 i32.mul i32.add f32.const 0.5 f32.store
          i32.const 288 i32.const 388 i32.load i32.const 4 i32.mul i32.add f32.const 0.5 f32.store
        end
        i32.const 640 i32.const 0 i32.store
        i32.const 2"#,
    );
    let mut config = RuntimeConfig::default();
    config.max_block_frames = 8;
    config.max_event_instances = 2;
    config.max_logical_voices = 4;
    config.max_physical_voices = 4;
    config.max_snapshot_instances = 1;
    config.max_bank_handles = 1;
    config.max_mixer_buses = 1;
    config.critical_callback_capacity = 4;
    let mut runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let bank = control
        .mount_program_with_plugins(
            rid(204),
            0,
            program,
            media,
            vec![
                PluginModule {
                    resource_id: generator_module,
                    bytes: generator_wasm.into(),
                },
                PluginModule {
                    resource_id: instrument_module,
                    bytes: instrument_wasm.into(),
                },
            ],
        )
        .unwrap();
    let stream = control.external_source_create_event_stream(8, 0).unwrap();
    let instance = control.event_create(bank, event_id).unwrap();
    control
        .event_bind_external(instance, rid(205), stream)
        .unwrap();
    control.event_start(instance).unwrap();
    let mut output = [0.0_f32; 8];
    runtime.render(4, &mut output).unwrap();
    assert_eq!(output, [0.0, 0.0, 0.0, 0.0, 0.5, 0.5, 0.0, 0.0]);
}

#[test]
fn scheduled_start_is_sample_accurate() {
    let mut config = RuntimeConfig::default();
    config.max_event_instances = 4;
    config.max_snapshot_instances = 2;
    config.max_bank_handles = 2;
    config.critical_callback_capacity = 8;
    let mut runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let (program, media, event_id) = runtime_program();
    let bank = control.mount_program(rid(31), 0, program, media).unwrap();
    control.set_locale("ja-JP").unwrap();
    let event = control.event_create(bank, event_id).unwrap();
    control.set_locale("en-US").unwrap();
    assert_eq!(control.event_get_locale(event).unwrap().as_ref(), "ja-JP");
    control.event_start_at(event, 2).unwrap();
    let mut output = [0.0; 8];
    runtime.render(4, &mut output).unwrap();
    assert_eq!(output, [0.0, 0.0, 0.0, 0.0, 0.25, 0.25, 0.5, 0.5]);
    assert_eq!(control.event_get_position(event).unwrap(), TimeTick(41_667));
    let mut started_at = None;
    control.dispatch_callbacks(|record| {
        if record.callback_type == CallbackType::EventStarted {
            started_at = Some(record.runtime_sample_time);
        }
    });
    assert_eq!(started_at, Some(2));
}

#[test]
fn scope_closes_descendants_and_retires_after_events_finish() {
    let mut config = RuntimeConfig::default();
    config.max_event_instances = 4;
    config.max_scope_handles = 4;
    config.max_snapshot_instances = 2;
    config.max_bank_handles = 2;
    config.critical_callback_capacity = 8;
    let mut runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let root = control.scope_create(None).unwrap();
    let child = control.scope_create(Some(root)).unwrap();
    control.scope_set_parameter(root, rid(99), 0.5).unwrap();
    let (program, media, event_id) = runtime_program();
    let bank = control.mount_program(rid(32), 0, program, media).unwrap();
    let event = control
        .event_create_in_scope(bank, event_id, Some(child))
        .unwrap();
    control.event_start(event).unwrap();
    runtime.render(1, &mut [0.0; 2]).unwrap();
    control.scope_destroy(root).unwrap();
    assert!(
        control
            .event_create_in_scope(bank, event_id, Some(child))
            .is_err()
    );
    runtime.render(1, &mut [0.0; 2]).unwrap();
    control.dispatch_callbacks(|_| {});
    assert!(control.scope_set_switch(child, rid(98), 1).is_err());
    assert!(control.scope_set_switch(root, rid(98), 1).is_err());
}

#[test]
fn external_source_release_waits_for_bound_event_lifetime() {
    let (mut program, media, event_id) = runtime_program();
    let slot = rid(88);
    program.nodes[0].kind = NodeKind::ExternalSource;
    program.nodes[0].payload = NodePayload::ExternalSource {
        slot,
        missing_policy: MissingPolicy::FailEvent,
        timeout: TimeTick(0),
        fallback: NodeIndex::INVALID,
    };
    assert!(program.validate_self_playable(event_id).is_err());
    let mut config = RuntimeConfig::default();
    config.max_event_instances = 4;
    config.max_snapshot_instances = 2;
    config.max_bank_handles = 2;
    config.critical_callback_capacity = 8;
    let mut runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let bank = control.mount_program(rid(34), 0, program, media).unwrap();
    let source = control
        .external_source_create_pcm(
            PcmMedia {
                resource_id: ResourceId::ZERO,
                sample_rate: 48_000,
                channels: 1,
                frames: Arc::from([0.75, -0.75]),
            },
            0x1234,
        )
        .unwrap();
    let event = control.event_create(bank, event_id).unwrap();
    control.event_bind_external(event, slot, source).unwrap();
    control.external_source_release(source).unwrap();
    control.event_start(event).unwrap();
    let mut output = [0.0; 4];
    runtime.render(2, &mut output).unwrap();
    assert_eq!(output, [0.75, 0.75, -0.75, -0.75]);
    let mut released = false;
    control.dispatch_callbacks(|record| {
        released |= record.callback_type == CallbackType::ExternalReleased;
    });
    assert!(!released);
    runtime.render(1, &mut [0.0; 2]).unwrap();
    control.dispatch_callbacks(|record| {
        if record.callback_type == CallbackType::ExternalReleased {
            assert_eq!(record.handle, source);
            assert_eq!(record.user_data, 0x1234);
            released = true;
        }
    });
    assert!(released);
}

#[test]
fn external_audio_stream_uses_bounded_ring_and_survives_starvation() {
    let (mut program, media, event_id) = runtime_program();
    let slot = rid(89);
    program.nodes[0].kind = NodeKind::ExternalSource;
    program.nodes[0].payload = NodePayload::ExternalSource {
        slot,
        missing_policy: MissingPolicy::FailEvent,
        timeout: TimeTick(0),
        fallback: NodeIndex::INVALID,
    };
    let mut config = RuntimeConfig::default();
    config.max_event_instances = 2;
    config.max_snapshot_instances = 1;
    config.max_bank_handles = 1;
    config.critical_callback_capacity = 4;
    let mut runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let bank = control.mount_program(rid(35), 0, program, media).unwrap();
    let source = control
        .external_source_create_audio_stream(48_000, 1, 2, 0x5678)
        .unwrap();
    assert_eq!(
        control
            .external_audio_stream_write(source, &[0.25, -0.25, 1.0])
            .unwrap(),
        2
    );
    let event = control.event_create(bank, event_id).unwrap();
    control.event_bind_external(event, slot, source).unwrap();
    control.event_start(event).unwrap();
    assert!(matches!(
        control.event_seek(event, TimeTick(0)),
        Err(auralia::AuraliaError::UnsupportedFeature(_))
    ));
    let mut first = [0.0_f32; 6];
    runtime.render(3, &mut first).unwrap();
    assert_eq!(first, [0.25, 0.25, -0.25, -0.25, 0.0, 0.0]);
    assert_eq!(
        control.event_get_state(event).unwrap(),
        auralia::runtime::EventState::Active
    );
    assert_eq!(
        control
            .external_audio_stream_write(source, &[0.75])
            .unwrap(),
        1
    );
    control.external_audio_stream_close(source).unwrap();
    control.external_source_release(source).unwrap();
    let mut second = [0.0_f32; 4];
    runtime.render(2, &mut second).unwrap();
    assert_eq!(second, [0.75, 0.75, 0.0, 0.0]);
    let mut released = false;
    control.dispatch_callbacks(|record| {
        if record.callback_type == CallbackType::ExternalReleased {
            released = true;
        }
    });
    assert!(!released);
    runtime.render(1, &mut [0.0; 2]).unwrap();
    control.dispatch_callbacks(|record| {
        if record.callback_type == CallbackType::ExternalReleased {
            assert_eq!(record.handle, source);
            assert_eq!(record.user_data, 0x5678);
            released = true;
        }
    });
    assert!(released);
}

#[test]
fn external_event_stream_is_bounded_timestamped_and_owned() {
    assert_eq!(
        std::mem::size_of::<auralia::ffi::AuraliaEventRecordV1>(),
        32
    );
    let (mut program, media, event_id) = runtime_program();
    let slot = rid(93);
    program.nodes[0].kind = NodeKind::ExternalSource;
    program.nodes[0].payload = NodePayload::ExternalSource {
        slot,
        missing_policy: MissingPolicy::FailEvent,
        timeout: TimeTick(0),
        fallback: NodeIndex::INVALID,
    };
    let mut runtime = Runtime::new(RuntimeConfig::default()).unwrap();
    let control = runtime.control();
    let bank = control.mount_program(rid(94), 0, program, media).unwrap();
    let stream = control
        .external_source_create_event_stream(2, 0xBEEF)
        .unwrap();
    let events = [
        WasmEvent {
            event_type: 2,
            sample_offset: 3,
            note_or_target_id: 10,
            ..WasmEvent::default()
        },
        WasmEvent {
            event_type: 1,
            sample_offset: 3,
            note_or_target_id: 11,
            value1: 0.75,
            ..WasmEvent::default()
        },
        WasmEvent {
            event_type: 7,
            sample_offset: 4,
            id: 12,
            ..WasmEvent::default()
        },
    ];
    assert_eq!(
        control
            .external_event_stream_enqueue(
                stream,
                ExternalEventTimeDomain::RuntimeSampleTime,
                100,
                8,
                &events,
            )
            .unwrap(),
        2
    );
    let first = control.external_event_stream_pop(stream).unwrap().unwrap();
    let second = control.external_event_stream_pop(stream).unwrap().unwrap();
    assert_eq!(
        first.block_start + u64::from(first.event.sample_offset),
        103
    );
    assert_eq!(first.event.event_type, 2);
    assert_eq!(second.event.event_type, 1);
    assert!(first.insertion_serial < second.insertion_serial);
    assert!(control.external_event_stream_pop(stream).unwrap().is_none());
    assert!(
        control
            .external_event_stream_enqueue(
                stream,
                ExternalEventTimeDomain::EventLocal,
                0,
                4,
                &[WasmEvent {
                    event_type: 1,
                    sample_offset: 4,
                    ..WasmEvent::default()
                }],
            )
            .is_err()
    );

    control.external_event_stream_close(stream).unwrap();
    assert!(
        control
            .external_event_stream_enqueue(
                stream,
                ExternalEventTimeDomain::RuntimeSampleTime,
                0,
                1,
                &[WasmEvent {
                    event_type: 7,
                    ..WasmEvent::default()
                }],
            )
            .is_err()
    );
    control.external_source_release(stream).unwrap();
    runtime.render(1, &mut [0.0; 2]).unwrap();
    let mut released = false;
    control.dispatch_callbacks(|record| {
        if record.callback_type == CallbackType::ExternalReleased {
            assert_eq!(record.user_data, 0xBEEF);
            released = true;
        }
    });
    assert!(released);

    let bound_stream = control.external_source_create_event_stream(1, 0).unwrap();
    let prepared = control.event_create(bank, event_id).unwrap();
    control
        .event_bind_external(prepared, slot, bound_stream)
        .unwrap();
    assert!(matches!(
        control.event_start(prepared),
        Err(auralia::AuraliaError::UnsupportedFeature(4))
    ));
}

#[test]
fn external_wait_accepts_late_binding_and_times_out_fatally() {
    let (mut program, media, event_id) = runtime_program();
    let slot = rid(90);
    program.nodes[0].kind = NodeKind::ExternalSource;
    program.nodes[0].payload = NodePayload::ExternalSource {
        slot,
        missing_policy: MissingPolicy::Wait,
        timeout: TimeTick::from_authoring_samples(4, 48_000).unwrap(),
        fallback: NodeIndex::INVALID,
    };
    let mut runtime = Runtime::new(RuntimeConfig::default()).unwrap();
    let control = runtime.control();
    let bank = control.mount_program(rid(91), 0, program, media).unwrap();
    let source = control
        .external_source_create_pcm(
            PcmMedia {
                resource_id: rid(92),
                sample_rate: 48_000,
                channels: 1,
                frames: Arc::from([0.75, -0.75]),
            },
            0,
        )
        .unwrap();

    let late = control.event_create(bank, event_id).unwrap();
    control.event_start(late).unwrap();
    let mut waiting = [1.0_f32; 4];
    runtime.render(2, &mut waiting).unwrap();
    assert_eq!(waiting, [0.0; 4]);
    control.event_bind_external(late, slot, source).unwrap();
    let mut audible = [0.0_f32; 4];
    runtime.render(2, &mut audible).unwrap();
    assert_eq!(audible, [0.75, 0.75, -0.75, -0.75]);

    control.dispatch_callbacks(|_| {});
    let missing = control.event_create(bank, event_id).unwrap();
    control.event_start(missing).unwrap();
    runtime.render(8, &mut [0.0; 16]).unwrap();
    let diagnostic = control.pop_diagnostic().expect("Wait timeout diagnostic");
    assert_eq!(diagnostic.classification, DiagnosticClass::InstanceFatal);
    assert_eq!(diagnostic.runtime_handle, Some(missing));
    assert_eq!(diagnostic.resource_id, Some(slot));
    assert_eq!(diagnostic.runtime_sample_time, 8);
    let mut finished_at = None;
    control.dispatch_callbacks(|record| {
        if record.callback_type == CallbackType::EventFinished && record.handle == missing {
            finished_at = Some(record.runtime_sample_time);
        }
    });
    assert_eq!(finished_at, Some(8));
}

#[test]
fn runtime_sequence_is_temporal_not_layered() {
    let (mut program, mut media, event) = runtime_program();
    let second_id = rid(23);
    program.media.push(MediaDescriptor {
        resource_id: second_id,
        sample_rate: 48_000,
        channels: 1,
        decoded_frames: 2,
        loop_start: None,
        loop_end: None,
        class: MediaClass::ShortSfx,
        residency: MediaResidency::Resident,
        prefetch: TimeTick(0),
        encoding: MediaEncoding::PcmF32,
        source_sha256: [0; 32],
    });
    program.nodes.push(Node {
        kind: NodeKind::AudioSource,
        flags: 0,
        resource_index: ResourceIndex::INVALID,
        stable_identity: [3; 16],
        property_set: PropertySetIndex(0),
        payload: NodePayload::AudioSource {
            media: MediaDescriptorIndex(1),
            start_source_sample: 0,
            end_source_sample: None,
            loop_start: None,
            loop_end: None,
        },
    });
    program.nodes.push(Node {
        kind: NodeKind::Sequence,
        flags: 0,
        resource_index: ResourceIndex::INVALID,
        stable_identity: [4; 16],
        property_set: PropertySetIndex(0),
        payload: NodePayload::Sequence {
            children: vec![NodeIndex(0), NodeIndex(1)],
        },
    });
    program.events[0].root = NodeIndex(2);
    media.push(PcmMedia {
        resource_id: second_id,
        sample_rate: 48_000,
        channels: 1,
        frames: Arc::from([0.75, 1.0]),
    });
    let mut config = RuntimeConfig::default();
    config.max_event_instances = 4;
    config.max_snapshot_instances = 2;
    config.max_bank_handles = 2;
    config.critical_callback_capacity = 8;
    let mut runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let bank = control.mount_program(rid(31), 0, program, media).unwrap();
    control.event_play(bank, event).unwrap();
    let mut output = [0.0_f32; 12];
    runtime.render(6, &mut output).unwrap();
    assert_eq!(
        output,
        [
            0.25, 0.25, 0.5, 0.5, -0.25, -0.25, -0.5, -0.5, 0.75, 0.75, 1.0, 1.0
        ]
    );
}

#[test]
fn blend_parameter_updates_are_immediate_and_sample_scheduled() {
    let (mut program, mut media, event) = runtime_program();
    let parameter = rid(41);
    let second_media = rid(42);
    program.controls.push(ControlDefinition {
        resource_id: parameter,
        name: "Blend".into(),
        kind: ControlKind::Parameter,
        value_type: ControlValueType::F32,
        default: ControlValue::F32(0.0),
        min: Some(0.0),
        max: Some(1.0),
        enum_values: vec![],
        flags: 0,
    });
    program.media[0].decoded_frames = 2;
    program.media[0].loop_start = Some(0);
    program.media[0].loop_end = Some(2);
    media[0].frames = Arc::from([1.0, 1.0]);
    program.media.push(MediaDescriptor {
        resource_id: second_media,
        sample_rate: 48_000,
        channels: 1,
        decoded_frames: 2,
        loop_start: Some(0),
        loop_end: Some(2),
        class: MediaClass::ShortSfx,
        residency: MediaResidency::Resident,
        prefetch: TimeTick(0),
        encoding: MediaEncoding::PcmF32,
        source_sha256: [0; 32],
    });
    media.push(PcmMedia {
        resource_id: second_media,
        sample_rate: 48_000,
        channels: 1,
        frames: Arc::from([0.5, 0.5]),
    });
    program.nodes[0].payload = NodePayload::AudioSource {
        media: MediaDescriptorIndex(0),
        start_source_sample: 0,
        end_source_sample: None,
        loop_start: Some(0),
        loop_end: Some(2),
    };
    program.nodes.push(Node {
        kind: NodeKind::AudioSource,
        flags: 0,
        resource_index: ResourceIndex::INVALID,
        stable_identity: [42; 16],
        property_set: PropertySetIndex(1),
        payload: NodePayload::AudioSource {
            media: MediaDescriptorIndex(1),
            start_source_sample: 0,
            end_source_sample: None,
            loop_start: Some(0),
            loop_end: Some(2),
        },
    });
    program.nodes.push(Node {
        kind: NodeKind::Blend1D,
        flags: 0,
        resource_index: ResourceIndex::INVALID,
        stable_identity: [43; 16],
        property_set: PropertySetIndex(0),
        payload: NodePayload::Blend1D {
            parameter,
            curve: BlendCurve::Linear,
            release: TimeTick(0),
            points: vec![(0.0, NodeIndex(0)), (1.0, NodeIndex(1))],
        },
    });
    program.events[0].root = NodeIndex(2);

    let mut config = RuntimeConfig::default();
    config.max_event_instances = 2;
    config.max_logical_voices = 4;
    config.max_physical_voices = 2;
    config.max_snapshot_instances = 1;
    config.max_bank_handles = 1;
    config.critical_callback_capacity = 4;
    let mut runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let bank = control.mount_program(rid(40), 0, program, media).unwrap();
    let instance = control.event_play(bank, event).unwrap();
    control
        .event_set_parameter_at(instance, parameter, 1.0, 2)
        .unwrap();
    let mut scheduled = [0.0_f32; 8];
    runtime.render(4, &mut scheduled).unwrap();
    assert_eq!(scheduled, [1.0, 1.0, 1.0, 1.0, 0.5, 0.5, 0.5, 0.5]);
    control
        .event_set_parameter(instance, parameter, 0.0)
        .unwrap();
    let mut immediate = [0.0_f32; 4];
    runtime.render(2, &mut immediate).unwrap();
    assert_eq!(immediate, [1.0, 1.0, 1.0, 1.0]);
    control
        .event_ramp_parameter(
            instance,
            parameter,
            1.0,
            TimeTick::from_authoring_samples(2, 48_000).unwrap(),
        )
        .unwrap();
    let mut ramped = [0.0_f32; 6];
    runtime.render(3, &mut ramped).unwrap();
    assert_eq!(ramped, [1.0, 1.0, 0.75, 0.75, 0.5, 0.5]);
}

fn scoped_blend_program() -> (Program, Vec<PcmMedia>, ResourceId, ResourceId) {
    let (mut program, mut media, event) = runtime_program();
    let parameter = rid(181);
    let second_media = rid(182);
    program.controls.push(ControlDefinition {
        resource_id: parameter,
        name: "ScopedBlend".into(),
        kind: ControlKind::Parameter,
        value_type: ControlValueType::F32,
        default: ControlValue::F32(0.0),
        min: Some(0.0),
        max: Some(1.0),
        enum_values: vec![],
        flags: 0,
    });
    program.media[0].decoded_frames = 2;
    program.media[0].loop_start = Some(0);
    program.media[0].loop_end = Some(2);
    media[0].frames = Arc::from([1.0, 1.0]);
    program.media.push(MediaDescriptor {
        resource_id: second_media,
        sample_rate: 48_000,
        channels: 1,
        decoded_frames: 2,
        loop_start: Some(0),
        loop_end: Some(2),
        class: MediaClass::ShortSfx,
        residency: MediaResidency::Resident,
        prefetch: TimeTick(0),
        encoding: MediaEncoding::PcmF32,
        source_sha256: [0; 32],
    });
    media.push(PcmMedia {
        resource_id: second_media,
        sample_rate: 48_000,
        channels: 1,
        frames: Arc::from([0.5, 0.5]),
    });
    program.nodes[0].payload = NodePayload::AudioSource {
        media: MediaDescriptorIndex(0),
        start_source_sample: 0,
        end_source_sample: None,
        loop_start: Some(0),
        loop_end: Some(2),
    };
    program.nodes.push(Node {
        kind: NodeKind::AudioSource,
        flags: 0,
        resource_index: ResourceIndex::INVALID,
        stable_identity: [182; 16],
        property_set: PropertySetIndex(1),
        payload: NodePayload::AudioSource {
            media: MediaDescriptorIndex(1),
            start_source_sample: 0,
            end_source_sample: None,
            loop_start: Some(0),
            loop_end: Some(2),
        },
    });
    program.nodes.push(Node {
        kind: NodeKind::Blend1D,
        flags: 0,
        resource_index: ResourceIndex::INVALID,
        stable_identity: [183; 16],
        property_set: PropertySetIndex(0),
        payload: NodePayload::Blend1D {
            parameter,
            curve: BlendCurve::Linear,
            release: TimeTick(0),
            points: vec![(0.0, NodeIndex(0)), (1.0, NodeIndex(1))],
        },
    });
    program.events[0].root = NodeIndex(2);
    (program, media, event, parameter)
}

#[test]
fn scope_parameters_update_active_instances_at_exact_samples_with_precedence() {
    let (program, media, event, parameter) = scoped_blend_program();
    let mut config = RuntimeConfig::default();
    config.max_event_instances = 4;
    config.max_scope_handles = 4;
    config.max_logical_voices = 8;
    config.max_physical_voices = 4;
    config.max_snapshot_instances = 1;
    config.max_bank_handles = 1;
    config.critical_callback_capacity = 8;
    let mut runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let bank = control.mount_program(rid(180), 0, program, media).unwrap();
    let parent = control.scope_create(None).unwrap();
    let child = control.scope_create(Some(parent)).unwrap();
    control.scope_set_parameter(parent, parameter, 0.0).unwrap();
    let instance = control
        .event_create_in_scope(bank, event, Some(child))
        .unwrap();
    control.event_start(instance).unwrap();
    control
        .scope_set_parameter_at(parent, parameter, 1.0, 2)
        .unwrap();
    let mut scheduled = [0.0_f32; 8];
    runtime.render(4, &mut scheduled).unwrap();
    assert_eq!(scheduled, [1.0, 1.0, 1.0, 1.0, 0.5, 0.5, 0.5, 0.5]);

    control.scope_set_parameter(child, parameter, 0.0).unwrap();
    control
        .scope_set_parameter_at(parent, parameter, 1.0, 6)
        .unwrap();
    let mut child_wins = [0.0_f32; 6];
    runtime.render(3, &mut child_wins).unwrap();
    assert_eq!(child_wins, [1.0; 6]);

    control
        .event_set_parameter(instance, parameter, 1.0)
        .unwrap();
    control.scope_set_parameter(child, parameter, 0.0).unwrap();
    let mut instance_wins = [0.0_f32; 2];
    runtime.render(1, &mut instance_wins).unwrap();
    assert_eq!(instance_wins, [0.5, 0.5]);
}

#[test]
fn scheduled_scope_parameter_is_captured_by_an_instance_started_after_due_time() {
    let (program, media, event, parameter) = scoped_blend_program();
    let mut config = RuntimeConfig::default();
    config.max_event_instances = 2;
    config.max_scope_handles = 2;
    config.max_logical_voices = 4;
    config.max_physical_voices = 2;
    config.max_snapshot_instances = 1;
    config.max_bank_handles = 1;
    config.critical_callback_capacity = 4;
    let mut runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let bank = control.mount_program(rid(184), 0, program, media).unwrap();
    let scope = control.scope_create(None).unwrap();
    control.scope_set_parameter(scope, parameter, 0.0).unwrap();
    let instance = control
        .event_create_in_scope(bank, event, Some(scope))
        .unwrap();
    control
        .scope_set_parameter_at(scope, parameter, 1.0, 2)
        .unwrap();
    let mut silence = [0.0_f32; 6];
    runtime.render(3, &mut silence).unwrap();
    assert_eq!(silence, [0.0; 6]);
    control.event_start(instance).unwrap();
    let mut output = [0.0_f32; 2];
    runtime.render(1, &mut output).unwrap();
    assert_eq!(output, [0.5, 0.5]);
}

#[test]
fn timeline_play_clip_preserves_exact_authored_offset() {
    let (mut program, media, event) = runtime_program();
    let timeline_id = rid(27);
    program.timelines.push(Timeline {
        resource_id: timeline_id,
        items: vec![TimelineItem {
            start: TimeTick::from_authoring_samples(2, 48_000).unwrap(),
            duration: TimeTick::from_authoring_samples(2, 48_000).unwrap(),
            track: 0,
            kind: TimelineItemKind::Play(NodeIndex(0)),
            insertion_serial: 1,
        }],
        tempo: vec![],
        flags: 0,
    });
    program.nodes.push(Node {
        kind: NodeKind::Timeline,
        flags: 0,
        resource_index: ResourceIndex::INVALID,
        stable_identity: [27; 16],
        property_set: PropertySetIndex(0),
        payload: NodePayload::Timeline {
            timeline: auralia::ids::TimelineIndex(0),
        },
    });
    program.events[0].root = NodeIndex(1);
    let mut config = RuntimeConfig::default();
    config.max_event_instances = 2;
    config.max_snapshot_instances = 1;
    config.max_bank_handles = 1;
    config.critical_callback_capacity = 4;
    let mut runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let bank = control.mount_program(rid(26), 0, program, media).unwrap();
    control.event_play(bank, event).unwrap();
    let mut output = [0.0_f32; 8];
    runtime.render(4, &mut output).unwrap();
    assert_eq!(output, [0.0, 0.0, 0.0, 0.0, 0.25, 0.25, 0.5, 0.5]);
}

#[test]
fn timeline_play_action_expands_target_event_at_exact_offset() {
    let (mut program, media, target_event) = runtime_program();
    let timeline_event = rid(97);
    let mut event_properties = BTreeMap::new();
    event_properties.insert(PropertyId::GAIN_DB, PropertyValue::F32(-6.0));
    program.property_sets.push(event_properties);
    program.events[0].property_set = PropertySetIndex(2);
    program.timelines.push(Timeline {
        resource_id: rid(98),
        items: vec![
            TimelineItem {
                start: TimeTick::from_authoring_samples(2, 48_000).unwrap(),
                duration: TimeTick(0),
                track: 0,
                kind: TimelineItemKind::Action(Action::Play(target_event)),
                insertion_serial: 1,
            },
            TimelineItem {
                start: TimeTick::from_authoring_samples(4, 48_000).unwrap(),
                duration: TimeTick(0),
                track: 0,
                kind: TimelineItemKind::Action(Action::Stop {
                    target: target_event,
                    fade: TimeTick(0),
                }),
                insertion_serial: 2,
            },
        ],
        tempo: vec![],
        flags: 0,
    });
    program.nodes.push(Node {
        kind: NodeKind::Timeline,
        flags: 0,
        resource_index: ResourceIndex::INVALID,
        stable_identity: [98; 16],
        property_set: PropertySetIndex(0),
        payload: NodePayload::Timeline {
            timeline: auralia::ids::TimelineIndex(0),
        },
    });
    program.events.push(EventDefinition {
        resource_id: timeline_event,
        name: "TimelineAction".into(),
        root: NodeIndex(1),
        categories: vec![],
        output_bus: BusIndex(0),
        property_set: PropertySetIndex(0),
        flags: 0,
    });
    let mut runtime = Runtime::new(RuntimeConfig::default()).unwrap();
    let control = runtime.control();
    let bank = control.mount_program(rid(99), 0, program, media).unwrap();
    control.event_play(bank, timeline_event).unwrap();
    let mut output = [0.0_f32; 12];
    runtime.render(6, &mut output).unwrap();
    let gain = 10.0_f32.powf(-6.0 / 20.0);
    assert_eq!(&output[..4], &[0.0; 4]);
    for (actual, expected) in output[4..]
        .iter()
        .copied()
        .zip([0.25, 0.25, 0.5, 0.5, 0.0, 0.0, 0.0, 0.0])
    {
        assert!((actual - expected * gain).abs() < 1e-6);
    }
}

#[test]
fn timeline_stop_action_affects_target_instances_at_exact_sample() {
    let (mut program, media, target_event) = runtime_program();
    let timeline_event = rid(100);
    program.timelines.push(Timeline {
        resource_id: rid(101),
        items: vec![TimelineItem {
            start: TimeTick::from_authoring_samples(2, 48_000).unwrap(),
            duration: TimeTick(0),
            track: 0,
            kind: TimelineItemKind::Action(Action::Stop {
                target: target_event,
                fade: TimeTick(0),
            }),
            insertion_serial: 1,
        }],
        tempo: vec![],
        flags: 0,
    });
    program.nodes.push(Node {
        kind: NodeKind::Timeline,
        flags: 0,
        resource_index: ResourceIndex::INVALID,
        stable_identity: [100; 16],
        property_set: PropertySetIndex(0),
        payload: NodePayload::Timeline {
            timeline: auralia::ids::TimelineIndex(0),
        },
    });
    program.events.push(EventDefinition {
        resource_id: timeline_event,
        name: "Stopper".into(),
        root: NodeIndex(1),
        categories: vec![],
        output_bus: BusIndex(0),
        property_set: PropertySetIndex(0),
        flags: 0,
    });
    let mut runtime = Runtime::new(RuntimeConfig::default()).unwrap();
    let control = runtime.control();
    let bank = control.mount_program(rid(102), 0, program, media).unwrap();
    control.event_play(bank, target_event).unwrap();
    control.event_play(bank, timeline_event).unwrap();
    let mut output = [0.0_f32; 8];
    runtime.render(4, &mut output).unwrap();
    assert_eq!(output, [0.25, 0.25, 0.5, 0.5, 0.0, 0.0, 0.0, 0.0]);
}

#[test]
fn timeline_parameter_action_affects_blend_at_exact_sample() {
    let (mut program, mut media, event) = runtime_program();
    let parameter = rid(103);
    let second_media = rid(104);
    program.controls.push(ControlDefinition {
        resource_id: parameter,
        name: "Blend".into(),
        kind: ControlKind::Parameter,
        value_type: ControlValueType::F32,
        default: ControlValue::F32(0.0),
        min: Some(0.0),
        max: Some(1.0),
        enum_values: vec![],
        flags: 0,
    });
    program.media[0].decoded_frames = 1;
    program.media[0].loop_start = Some(0);
    program.media[0].loop_end = Some(1);
    media[0].frames = Arc::from([1.0]);
    program.nodes[0].payload = NodePayload::AudioSource {
        media: MediaDescriptorIndex(0),
        start_source_sample: 0,
        end_source_sample: None,
        loop_start: Some(0),
        loop_end: Some(1),
    };
    program.media.push(MediaDescriptor {
        resource_id: second_media,
        sample_rate: 48_000,
        channels: 1,
        decoded_frames: 1,
        loop_start: Some(0),
        loop_end: Some(1),
        class: MediaClass::ShortSfx,
        residency: MediaResidency::Resident,
        prefetch: TimeTick(0),
        encoding: MediaEncoding::PcmF32,
        source_sha256: [0; 32],
    });
    media.push(PcmMedia {
        resource_id: second_media,
        sample_rate: 48_000,
        channels: 1,
        frames: Arc::from([0.5]),
    });
    program.nodes.push(Node {
        kind: NodeKind::AudioSource,
        flags: 0,
        resource_index: ResourceIndex::INVALID,
        stable_identity: [104; 16],
        property_set: PropertySetIndex(1),
        payload: NodePayload::AudioSource {
            media: MediaDescriptorIndex(1),
            start_source_sample: 0,
            end_source_sample: None,
            loop_start: Some(0),
            loop_end: Some(1),
        },
    });
    program.nodes.push(Node {
        kind: NodeKind::Blend1D,
        flags: 0,
        resource_index: ResourceIndex::INVALID,
        stable_identity: [105; 16],
        property_set: PropertySetIndex(0),
        payload: NodePayload::Blend1D {
            parameter,
            curve: BlendCurve::Linear,
            release: TimeTick(0),
            points: vec![(0.0, NodeIndex(0)), (1.0, NodeIndex(1))],
        },
    });
    program.timelines.push(Timeline {
        resource_id: rid(106),
        items: vec![
            TimelineItem {
                start: TimeTick(0),
                duration: TimeTick(0),
                track: 0,
                kind: TimelineItemKind::Play(NodeIndex(2)),
                insertion_serial: 1,
            },
            TimelineItem {
                start: TimeTick::from_authoring_samples(2, 48_000).unwrap(),
                duration: TimeTick(0),
                track: 0,
                kind: TimelineItemKind::Action(Action::SetParameter {
                    target: parameter,
                    value: 1.0,
                }),
                insertion_serial: 2,
            },
        ],
        tempo: vec![],
        flags: 0,
    });
    program.nodes.push(Node {
        kind: NodeKind::Timeline,
        flags: 0,
        resource_index: ResourceIndex::INVALID,
        stable_identity: [106; 16],
        property_set: PropertySetIndex(0),
        payload: NodePayload::Timeline {
            timeline: auralia::ids::TimelineIndex(0),
        },
    });
    program.events[0].root = NodeIndex(3);
    let mut runtime = Runtime::new(RuntimeConfig::default()).unwrap();
    let control = runtime.control();
    let bank = control.mount_program(rid(107), 0, program, media).unwrap();
    control.event_play(bank, event).unwrap();
    let mut output = [0.0_f32; 8];
    runtime.render(4, &mut output).unwrap();
    assert_eq!(output, [1.0, 1.0, 1.0, 1.0, 0.5, 0.5, 0.5, 0.5]);
}

#[test]
fn timeline_snapshot_actions_apply_and_release_at_exact_samples() {
    let (mut program, mut media, event) = runtime_program();
    let snapshot = rid(108);
    program.media[0].decoded_frames = 1;
    program.media[0].loop_start = Some(0);
    program.media[0].loop_end = Some(1);
    media[0].frames = Arc::from([1.0]);
    program.nodes[0].payload = NodePayload::AudioSource {
        media: MediaDescriptorIndex(0),
        start_source_sample: 0,
        end_source_sample: None,
        loop_start: Some(0),
        loop_end: Some(1),
    };
    program.snapshots.push(SnapshotDefinition {
        resource_id: snapshot,
        name: "Duck".into(),
        priority: 0,
        singleton: false,
        modifiers: vec![SnapshotTarget {
            resource_id: event,
            property_or_parameter_id: u32::from(PropertyId::GAIN_DB.0),
            modifier: SnapshotModifier::AddDb(-12.0),
        }],
    });
    program.timelines.push(Timeline {
        resource_id: rid(109),
        items: vec![
            TimelineItem {
                start: TimeTick(0),
                duration: TimeTick(0),
                track: 0,
                kind: TimelineItemKind::Play(NodeIndex(0)),
                insertion_serial: 1,
            },
            TimelineItem {
                start: TimeTick::from_authoring_samples(1, 48_000).unwrap(),
                duration: TimeTick(0),
                track: 0,
                kind: TimelineItemKind::Action(Action::ApplySnapshot {
                    target: snapshot,
                    weight: 1.0,
                    fade: TimeTick(0),
                }),
                insertion_serial: 2,
            },
            TimelineItem {
                start: TimeTick::from_authoring_samples(3, 48_000).unwrap(),
                duration: TimeTick(0),
                track: 0,
                kind: TimelineItemKind::Action(Action::ReleaseSnapshot {
                    target: snapshot,
                    fade: TimeTick(0),
                }),
                insertion_serial: 3,
            },
        ],
        tempo: vec![],
        flags: 0,
    });
    program.nodes.push(Node {
        kind: NodeKind::Timeline,
        flags: 0,
        resource_index: ResourceIndex::INVALID,
        stable_identity: [109; 16],
        property_set: PropertySetIndex(0),
        payload: NodePayload::Timeline {
            timeline: auralia::ids::TimelineIndex(0),
        },
    });
    program.events[0].root = NodeIndex(1);
    let mut runtime = Runtime::new(RuntimeConfig::default()).unwrap();
    let control = runtime.control();
    let bank = control.mount_program(rid(110), 0, program, media).unwrap();
    control.event_play(bank, event).unwrap();
    let mut output = [0.0_f32; 10];
    runtime.render(5, &mut output).unwrap();
    let ducked = 10.0_f32.powf(-12.0 / 20.0);
    for (actual, expected) in output
        .iter()
        .step_by(2)
        .copied()
        .zip([1.0, ducked, ducked, 1.0, 1.0])
    {
        assert!((actual - expected).abs() < 1e-6);
    }
    let mut finished_at = None;
    control.dispatch_callbacks(|record| {
        if record.callback_type == CallbackType::SnapshotFinished {
            finished_at = Some(record.runtime_sample_time);
        }
    });
    assert_eq!(finished_at, Some(3));
}

#[test]
fn timeline_state_class_precedes_same_sample_play() {
    let (mut program, mut media, event) = runtime_program();
    let switch = rid(113);
    let second_media = rid(114);
    program.controls.push(ControlDefinition {
        resource_id: switch,
        name: "Surface".into(),
        kind: ControlKind::Switch,
        value_type: ControlValueType::Enum,
        default: ControlValue::Enum(0),
        min: None,
        max: None,
        enum_values: vec!["A".into(), "B".into()],
        flags: 0,
    });
    program.media[0].decoded_frames = 1;
    media[0].frames = Arc::from([1.0]);
    program.media.push(MediaDescriptor {
        resource_id: second_media,
        sample_rate: 48_000,
        channels: 1,
        decoded_frames: 1,
        loop_start: None,
        loop_end: None,
        class: MediaClass::ShortSfx,
        residency: MediaResidency::Resident,
        prefetch: TimeTick(0),
        encoding: MediaEncoding::PcmF32,
        source_sha256: [0; 32],
    });
    media.push(PcmMedia {
        resource_id: second_media,
        sample_rate: 48_000,
        channels: 1,
        frames: Arc::from([0.5]),
    });
    program.nodes.push(Node {
        kind: NodeKind::AudioSource,
        flags: 0,
        resource_index: ResourceIndex::INVALID,
        stable_identity: [114; 16],
        property_set: PropertySetIndex(1),
        payload: NodePayload::AudioSource {
            media: MediaDescriptorIndex(1),
            start_source_sample: 0,
            end_source_sample: None,
            loop_start: None,
            loop_end: None,
        },
    });
    program.nodes.push(Node {
        kind: NodeKind::Switch,
        flags: 0,
        resource_index: ResourceIndex::INVALID,
        stable_identity: [115; 16],
        property_set: PropertySetIndex(0),
        payload: NodePayload::Switch {
            control: switch,
            cases: vec![(0, NodeIndex(0)), (1, NodeIndex(1))],
            default: NodeIndex(0),
        },
    });
    program.timelines.push(Timeline {
        resource_id: rid(116),
        items: vec![
            TimelineItem {
                start: TimeTick(0),
                duration: TimeTick(0),
                track: 0,
                kind: TimelineItemKind::Play(NodeIndex(2)),
                insertion_serial: 1,
            },
            TimelineItem {
                start: TimeTick(0),
                duration: TimeTick(0),
                track: 0,
                kind: TimelineItemKind::Action(Action::SetSwitch {
                    target: switch,
                    value: 1,
                }),
                insertion_serial: 2,
            },
        ],
        tempo: vec![],
        flags: 0,
    });
    program.nodes.push(Node {
        kind: NodeKind::Timeline,
        flags: 0,
        resource_index: ResourceIndex::INVALID,
        stable_identity: [116; 16],
        property_set: PropertySetIndex(0),
        payload: NodePayload::Timeline {
            timeline: auralia::ids::TimelineIndex(0),
        },
    });
    program.events[0].root = NodeIndex(3);
    let mut runtime = Runtime::new(RuntimeConfig::default()).unwrap();
    let control = runtime.control();
    let bank = control.mount_program(rid(117), 0, program, media).unwrap();
    control.event_play(bank, event).unwrap();
    let mut output = [0.0_f32; 2];
    runtime.render(1, &mut output).unwrap();
    assert_eq!(output, [0.5, 0.5]);
}

#[test]
fn timeline_cues_keep_exact_runtime_time_and_same_sample_order() {
    let (mut program, media, event) = runtime_program();
    let sample_tick = |sample| TimeTick::from_authoring_samples(sample, 48_000).unwrap();
    program.timelines.push(Timeline {
        resource_id: rid(35),
        items: vec![
            TimelineItem {
                start: sample_tick(2),
                duration: TimeTick(0),
                track: 0,
                kind: TimelineItemKind::Marker(7),
                insertion_serial: 1,
            },
            TimelineItem {
                start: sample_tick(3),
                duration: TimeTick(0),
                track: 0,
                kind: TimelineItemKind::Action(Action::EmitCallback(8)),
                insertion_serial: 2,
            },
            TimelineItem {
                start: sample_tick(3),
                duration: TimeTick(0),
                track: 0,
                kind: TimelineItemKind::Action(Action::Trigger(9)),
                insertion_serial: 3,
            },
        ],
        tempo: vec![],
        flags: 0,
    });
    program.nodes.push(Node {
        kind: NodeKind::Timeline,
        flags: 0,
        resource_index: ResourceIndex::INVALID,
        stable_identity: [35; 16],
        property_set: PropertySetIndex(0),
        payload: NodePayload::Timeline {
            timeline: auralia::ids::TimelineIndex(0),
        },
    });
    program.events[0].root = NodeIndex(1);

    let mut runtime = Runtime::new(RuntimeConfig::default()).unwrap();
    let control = runtime.control();
    let bank = control.mount_program(rid(36), 0, program, media).unwrap();
    let instance = control.event_create(bank, event).unwrap();
    control.event_start_at(instance, 5).unwrap();
    runtime.render(9, &mut [0.0; 18]).unwrap();
    let mut cues = Vec::new();
    control.dispatch_callbacks(|record| {
        if matches!(
            record.callback_type,
            CallbackType::Marker | CallbackType::User | CallbackType::Trigger
        ) {
            cues.push((
                record.callback_type,
                record.marker_or_user_id,
                record.runtime_sample_time,
            ));
        }
    });
    assert_eq!(
        cues,
        vec![
            (CallbackType::Marker, 7, 7),
            (CallbackType::User, 8, 8),
            (CallbackType::Trigger, 9, 8),
        ]
    );
}

#[test]
fn timeline_callback_overflow_is_recoverable_and_does_not_stop_render() {
    let (mut program, media, event) = runtime_program();
    program.timelines.push(Timeline {
        resource_id: rid(95),
        items: (0..3)
            .map(|index| TimelineItem {
                start: TimeTick(0),
                duration: TimeTick(0),
                track: 0,
                kind: TimelineItemKind::Action(Action::EmitCallback(index + 1)),
                insertion_serial: u64::from(index),
            })
            .collect(),
        tempo: vec![],
        flags: 0,
    });
    program.nodes.push(Node {
        kind: NodeKind::Timeline,
        flags: 0,
        resource_index: ResourceIndex::INVALID,
        stable_identity: [95; 16],
        property_set: PropertySetIndex(0),
        payload: NodePayload::Timeline {
            timeline: auralia::ids::TimelineIndex(0),
        },
    });
    program.events[0].root = NodeIndex(1);
    let mut config = RuntimeConfig::default();
    config.callback_queue_capacity = 1;
    let mut runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let bank = control.mount_program(rid(96), 0, program, media).unwrap();
    control.event_play(bank, event).unwrap();
    runtime.render(1, &mut [0.0; 2]).unwrap();
    assert_eq!(control.diagnostic_count(), 2);
    for _ in 0..2 {
        let diagnostic = control.pop_diagnostic().unwrap();
        assert_eq!(diagnostic.code, 0x4002);
        assert_eq!(diagnostic.classification, DiagnosticClass::Recoverable);
        assert_eq!(diagnostic.runtime_sample_time, 0);
    }
    let mut callbacks = Vec::new();
    control.dispatch_callbacks(|record| callbacks.push(record.callback_type));
    assert!(callbacks.contains(&CallbackType::EventStarted));
    assert!(callbacks.contains(&CallbackType::EventFinished));
    assert_eq!(
        callbacks
            .iter()
            .filter(|kind| **kind == CallbackType::User)
            .count(),
        1
    );
}

#[test]
fn event_state_position_duration_pause_and_seek() {
    let (program, media, event) = runtime_program();
    let mut config = RuntimeConfig::default();
    config.max_event_instances = 4;
    config.max_snapshot_instances = 2;
    config.max_bank_handles = 2;
    config.critical_callback_capacity = 8;
    let mut runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let bank = control.mount_program(rid(32), 0, program, media).unwrap();
    let handle = control.event_create(bank, event).unwrap();
    assert_eq!(
        control.event_get_state(handle).unwrap(),
        auralia::runtime::EventState::Prepared
    );
    control.event_start(handle).unwrap();
    assert_eq!(
        control.event_get_state(handle).unwrap(),
        auralia::runtime::EventState::Scheduled
    );
    assert_eq!(
        control.event_get_duration_hint(handle).unwrap(),
        Some(TimeTick::from_authoring_samples(4, 48_000).unwrap())
    );
    let mut first = [0.0_f32; 4];
    runtime.render(2, &mut first).unwrap();
    assert_eq!(
        control.event_get_state(handle).unwrap(),
        auralia::runtime::EventState::Active
    );
    assert_eq!(
        control.event_get_position(handle).unwrap(),
        TimeTick::from_authoring_samples(2, 48_000).unwrap()
    );
    control.event_pause(handle, true).unwrap();
    let mut silent = [1.0_f32; 2];
    runtime.render(1, &mut silent).unwrap();
    assert_eq!(silent, [0.0, 0.0]);
    assert_eq!(
        control.event_get_state(handle).unwrap(),
        auralia::runtime::EventState::Paused
    );
    assert_eq!(
        control.event_get_position(handle).unwrap(),
        TimeTick::from_authoring_samples(2, 48_000).unwrap()
    );
    control.event_seek(handle, TimeTick(0)).unwrap();
    control.event_pause(handle, false).unwrap();
    let mut replay = [0.0_f32; 2];
    runtime.render(1, &mut replay).unwrap();
    assert_eq!(replay, [0.25, 0.25]);
}

#[test]
fn bank_unload_retires_handle_but_preserves_active_generation() {
    let (program, media, event) = runtime_program();
    let mut config = RuntimeConfig::default();
    config.max_event_instances = 4;
    config.max_snapshot_instances = 2;
    config.max_bank_handles = 2;
    config.critical_callback_capacity = 8;
    let mut runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let bank = control.mount_program(rid(33), 0, program, media).unwrap();
    let playing = control.event_play(bank, event).unwrap();
    control.bank_unload(bank).unwrap();
    assert!(control.event_create(bank, event).is_err());
    let mut output = [0.0_f32; 8];
    runtime.render(4, &mut output).unwrap();
    assert_eq!(output, [0.25, 0.25, 0.5, 0.5, -0.25, -0.25, -0.5, -0.5]);
    let mut callbacks = Vec::new();
    control.dispatch_callbacks(|record| callbacks.push((record.callback_type, record.handle)));
    assert!(callbacks.contains(&(CallbackType::EventFinished, playing)));
    assert!(
        !callbacks
            .iter()
            .any(|(kind, _)| *kind == CallbackType::BankFreed)
    );
    let mut silence = [0.0_f32; 2];
    runtime.render(1, &mut silence).unwrap();
    control.dispatch_callbacks(|record| callbacks.push((record.callback_type, record.handle)));
    assert!(callbacks.contains(&(CallbackType::BankFreed, bank)));
}

#[test]
fn hot_reload_routes_new_instances_to_new_generation_only() {
    let logical_bank = rid(45);
    let (program_v1, media_v1, event_id) = runtime_program();
    let mut media_v2 = media_v1.clone();
    media_v2[0].frames = Arc::from([0.75, 0.75, 0.75, 0.75]);
    let mut config = RuntimeConfig::default();
    config.max_event_instances = 4;
    config.max_snapshot_instances = 2;
    config.max_bank_handles = 3;
    config.critical_callback_capacity = 9;
    let mut runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let old_bank = control
        .mount_program(logical_bank, 0, program_v1.clone(), media_v1)
        .unwrap();
    let old_event = control.event_create(old_bank, event_id).unwrap();
    let _new_bank = control
        .mount_program(logical_bank, 0, program_v1, media_v2)
        .unwrap();
    assert!(control.event_create(old_bank, event_id).is_err());
    let new_event = control
        .event_create_resolved(logical_bank, event_id)
        .unwrap();
    control.event_start(old_event).unwrap();
    control.event_start(new_event).unwrap();
    let mut output = [0.0; 2];
    runtime.render(1, &mut output).unwrap();
    assert_eq!(output, [1.0, 1.0]);
}

#[test]
fn hot_reload_updates_runtime_mixer_for_old_looping_voice() {
    let mut config = RuntimeConfig::default();
    config.max_event_instances = 2;
    config.max_snapshot_instances = 1;
    config.max_bank_handles = 2;
    config.critical_callback_capacity = 8;
    let mut runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let (mut old_program, old_media, event) = runtime_program();
    let NodePayload::AudioSource {
        loop_start,
        loop_end,
        ..
    } = &mut old_program.nodes[0].payload
    else {
        unreachable!()
    };
    *loop_start = Some(0);
    *loop_end = Some(4);
    old_program.media[0].loop_start = Some(0);
    old_program.media[0].loop_end = Some(4);
    let mut new_program = old_program.clone();
    new_program.property_sets.push(BTreeMap::from([(
        PropertyId::GAIN_DB,
        PropertyValue::F32(-6.0),
    )]));
    new_program.buses[0].property_set = PropertySetIndex(2);
    let logical_bank = rid(215);
    let old_bank = control
        .mount_program(logical_bank, 0, old_program, old_media.clone())
        .unwrap();
    control.event_play(old_bank, event).unwrap();
    let mut output = [0.0_f32; 8];
    runtime.render(4, &mut output).unwrap();
    assert_eq!(output[0], 0.25);

    control
        .mount_program(logical_bank, 0, new_program, old_media)
        .unwrap();
    runtime.render(4, &mut output).unwrap();
    let gain = 10.0_f32.powf(-6.0 / 20.0);
    assert!((output[0] - 0.25 * gain).abs() < 1e-6);
}

#[test]
fn resolver_snapshot_requires_dependencies_and_one_project_namespace() {
    let namespace = [7; 16];
    let dependency_id = rid(46);
    let primary_id = rid(47);
    let (program, media, event_id) = runtime_program();
    let mut config = RuntimeConfig::default();
    config.max_event_instances = 4;
    config.max_snapshot_instances = 2;
    config.max_bank_handles = 4;
    config.critical_callback_capacity = 10;
    let runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let primary = control
        .mount_program_with_metadata(
            primary_id,
            namespace,
            vec![dependency_id],
            0,
            program.clone(),
            media.clone(),
        )
        .unwrap();
    assert!(control.event_create(primary, event_id).is_err());
    control
        .mount_program_with_metadata(
            dependency_id,
            namespace,
            vec![],
            0,
            program.clone(),
            media.clone(),
        )
        .unwrap();
    assert!(control.event_create(primary, event_id).is_ok());
    assert!(
        control
            .mount_program_with_metadata(rid(48), [8; 16], vec![], 0, program, media)
            .is_err()
    );
}

#[test]
fn category_gain_pause_resume_and_stop_apply_to_members() {
    let (mut program, media, event) = runtime_program();
    let category = rid(40);
    program.categories.push(CategoryDefinition {
        resource_id: category,
        name: "Sfx".into(),
        default_gain_db: -2.0,
        priority_offset: 0,
        limit: None,
        policy: LimitPolicy::StopLowestPriority,
    });
    program.events[0].categories.push(CategoryIndex(0));
    let mut config = RuntimeConfig::default();
    config.max_event_instances = 4;
    config.max_snapshot_instances = 2;
    config.max_bank_handles = 2;
    config.critical_callback_capacity = 8;
    let mut runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let bank = control.mount_program(rid(41), 0, program, media).unwrap();
    control.set_category_gain(category, -6.0).unwrap();
    let handle = control.event_play(bank, event).unwrap();
    let gain = 10.0_f32.powf(-8.0 / 20.0);
    let mut first = [0.0_f32; 2];
    runtime.render(1, &mut first).unwrap();
    assert!((first[0] - 0.25 * gain).abs() < 1e-6);
    control.set_category_paused(category, true).unwrap();
    let before = control.event_get_position(handle).unwrap();
    let mut silent = [1.0_f32; 2];
    runtime.render(1, &mut silent).unwrap();
    assert_eq!(silent, [0.0, 0.0]);
    assert_eq!(control.event_get_position(handle).unwrap(), before);
    control.set_category_paused(category, false).unwrap();
    let mut second = [0.0_f32; 2];
    runtime.render(1, &mut second).unwrap();
    assert!((second[0] - 0.5 * gain).abs() < 1e-6);
    control.stop_category(category, TimeTick(0)).unwrap();
    let mut stopped = [1.0_f32; 2];
    runtime.render(1, &mut stopped).unwrap();
    assert_eq!(stopped, [0.0, 0.0]);
}

#[test]
fn category_limit_rejects_new_in_deterministic_admission_order() {
    let (mut program, media, event) = runtime_program();
    let category = rid(44);
    program.categories.push(CategoryDefinition {
        resource_id: category,
        name: "Solo".into(),
        default_gain_db: 0.0,
        priority_offset: 0,
        limit: Some(1),
        policy: LimitPolicy::RejectNew,
    });
    program.events[0].categories.push(CategoryIndex(0));
    let mut config = RuntimeConfig::default();
    config.max_event_instances = 4;
    config.max_snapshot_instances = 2;
    config.max_bank_handles = 2;
    config.critical_callback_capacity = 8;
    let mut runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let bank = control.mount_program(rid(45), 0, program, media).unwrap();
    let first = control.event_play(bank, event).unwrap();
    let second = control.event_play(bank, event).unwrap();
    let mut output = [0.0_f32; 2];
    runtime.render(1, &mut output).unwrap();
    assert_eq!(
        control.event_get_state(first).unwrap(),
        auralia::runtime::EventState::Active
    );
    assert_eq!(
        control.event_get_state(second).unwrap(),
        auralia::runtime::EventState::FinishedBeforeAudible
    );
    let decision = control.pop_voice_decision().unwrap();
    assert_eq!(decision.kind, auralia::runtime::VoiceDecisionKind::Reject);
    assert_eq!(decision.winner_handle, second);
}

#[test]
fn snapshot_fades_in_sample_domain_and_invalidates_after_callback() {
    let (mut program, media, event) = runtime_program();
    let snapshot_id = rid(42);
    program.snapshots.push(SnapshotDefinition {
        resource_id: snapshot_id,
        name: "Duck".into(),
        priority: 10,
        singleton: true,
        modifiers: vec![SnapshotTarget {
            resource_id: event,
            property_or_parameter_id: u32::from(PropertyId::GAIN_DB.0),
            modifier: SnapshotModifier::AddDb(-12.0),
        }],
    });
    let mut config = RuntimeConfig::default();
    config.max_event_instances = 4;
    config.max_snapshot_instances = 2;
    config.max_bank_handles = 2;
    config.critical_callback_capacity = 8;
    let mut runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let bank = control.mount_program(rid(43), 0, program, media).unwrap();
    let snapshot = control
        .snapshot_apply(
            bank,
            snapshot_id,
            1.0,
            TimeTick::from_authoring_samples(2, 48_000).unwrap(),
        )
        .unwrap();
    let playing = control.event_play(bank, event).unwrap();
    let mut output = [0.0_f32; 8];
    runtime.render(4, &mut output).unwrap();
    let half = 10.0_f32.powf(-6.0 / 20.0);
    let full = 10.0_f32.powf(-12.0 / 20.0);
    assert!((output[0] - 0.25).abs() < 1e-6);
    assert!((output[2] - 0.5 * half).abs() < 1e-6);
    assert!((output[4] + 0.25 * full).abs() < 1e-6);
    assert!((output[6] + 0.5 * full).abs() < 1e-6);
    let mut callbacks = Vec::new();
    control.dispatch_callbacks(|record| callbacks.push((record.callback_type, record.handle)));
    assert!(callbacks.contains(&(CallbackType::EventFinished, playing)));
    control.snapshot_release(snapshot, TimeTick(0)).unwrap();
    let mut silence = [0.0_f32; 2];
    runtime.render(1, &mut silence).unwrap();
    control.dispatch_callbacks(|record| callbacks.push((record.callback_type, record.handle)));
    assert!(callbacks.contains(&(CallbackType::SnapshotFinished, snapshot)));
    assert!(
        control
            .snapshot_set_weight(snapshot, 1.0, TimeTick(0))
            .is_err()
    );
}

#[test]
fn c_abi_config_runtime_and_pull_render_roundtrip() {
    use auralia::ffi::*;
    use std::{
        mem::{MaybeUninit, size_of},
        ptr,
    };
    assert_eq!(size_of::<AuraliaCallbackRecord>(), 56);
    assert_eq!(size_of::<AuraliaDiagnosticRecord>(), 88);
    assert_eq!(size_of::<AuraliaVoiceDecisionRecord>(), 120);
    assert_eq!(size_of::<AuraliaEventRecordV1>(), 32);
    let mut config = MaybeUninit::<AuraliaRuntimeConfig>::uninit();
    assert_eq!(
        unsafe { auralia_runtime_config_init(config.as_mut_ptr()) },
        AURALIA_OK
    );
    let config = unsafe { config.assume_init() };
    assert_eq!(config.abi_version, auralia::RUNTIME_ABI_VERSION);
    let mut runtime: *mut AuraliaRuntime = ptr::null_mut();
    assert_eq!(
        unsafe { auralia_runtime_create(&config, &mut runtime) },
        AURALIA_OK
    );
    assert!(!runtime.is_null());
    let debug_resource = rid(2).0;
    assert_eq!(
        unsafe {
            auralia_debug_set_live_tuning_f32(
                runtime,
                debug_resource.as_ptr(),
                PropertyId::GAIN_DB.0,
                -6.0,
            )
        },
        AURALIA_OK
    );
    assert_eq!(
        unsafe {
            auralia_debug_set_live_tuning_f32(
                runtime,
                debug_resource.as_ptr(),
                PropertyId::GAIN_DB.0,
                f32::NAN,
            )
        },
        AURALIA_INVALID_ARGUMENT
    );
    assert_eq!(
        unsafe {
            auralia_debug_remove_live_tuning(
                runtime,
                debug_resource.as_ptr(),
                PropertyId::GAIN_DB.0,
            )
        },
        AURALIA_OK
    );
    assert_eq!(
        unsafe { auralia_debug_clear_live_tuning(runtime) },
        AURALIA_OK
    );
    let descriptor = AuraliaEventStreamDescriptor {
        struct_size: size_of::<AuraliaEventStreamDescriptor>() as u32,
        capacity_events: 1,
        user_data: 7,
    };
    let mut event_stream = 0;
    assert_eq!(
        unsafe {
            auralia_external_source_create_event_stream(runtime, &descriptor, &mut event_stream)
        },
        AURALIA_OK
    );
    let event_record = AuraliaEventRecordV1 {
        event_type: 7,
        flags: 0,
        sample_offset: 0,
        note_or_target_id: 0,
        value0: 0.0,
        value1: 0.0,
        id: 99,
        reserved: 0,
    };
    let mut written = 0;
    assert_eq!(
        unsafe {
            auralia_event_stream_enqueue(
                runtime,
                event_stream,
                1,
                0,
                1,
                &event_record,
                1,
                &mut written,
            )
        },
        AURALIA_OK
    );
    assert_eq!(written, 1);
    assert_eq!(
        unsafe { auralia_event_stream_close(runtime, event_stream) },
        AURALIA_OK
    );
    assert_eq!(
        unsafe { auralia_external_source_release(runtime, event_stream) },
        AURALIA_OK
    );
    let mut output = [1.0_f32; 2];
    assert_eq!(
        unsafe { auralia_runtime_render(runtime, 1, output.as_mut_ptr(), output.len()) },
        AURALIA_OK
    );
    assert_eq!(output, [0.0, 0.0]);
    let mut sample_time = 0;
    assert_eq!(
        unsafe { auralia_runtime_get_sample_time(runtime, &mut sample_time) },
        AURALIA_OK
    );
    assert_eq!(sample_time, 1);
    let mut decision_count = u32::MAX;
    assert_eq!(
        unsafe { auralia_runtime_voice_decision_count(runtime, &mut decision_count) },
        AURALIA_OK
    );
    assert_eq!(decision_count, 0);
    let mut decision = MaybeUninit::<AuraliaVoiceDecisionRecord>::uninit();
    let mut present = true;
    assert_eq!(
        unsafe { auralia_runtime_pop_voice_decision(runtime, decision.as_mut_ptr(), &mut present) },
        AURALIA_OK
    );
    assert!(!present);
    unsafe { auralia_runtime_destroy(runtime) };
}

#[test]
fn compiler_bank_and_runtime_end_to_end() {
    use auralia::{
        artifact::{build_bank, load_bank},
        compiler::compile_project,
        project::{ProjectManifest, project_revision},
    };
    use std::fs;
    let temp = tempfile::tempdir().unwrap();
    fs::create_dir(temp.path().join("audio")).unwrap();
    fs::create_dir(temp.path().join("media")).unwrap();
    fs::write(
        temp.path().join("Auralia.toml"),
        r#"source_roots=["audio"]
media_roots=["media"]
[project]
name="Fixture"
namespace="01900000-0000-7000-8000-000000000001"
language="0.4"
authoring_sample_rate=48000
"#,
    )
    .unwrap();
    fs::write(
        temp.path().join("audio/main.aur"),
        r#"auralia "0.4";
workunit Main { domain Content; mount ""; }
@id("01900000-0000-7000-8000-000000000010") mixer MainMixer {
  @id("01900000-0000-7000-8000-000000000011") bus Master {
    @id("01900000-0000-7000-8000-000000000012") bus SFX { gain_db -1dB; }
  }
}
@id("01900000-0000-7000-8000-000000000009") @display("Sound Effects") @tooltip("Fixture category") @group("Mix") @order("10")
category Sfx { gain_db -2dB; priority_offset 3; limit 8; policy StopQuietest; }
@id("01900000-0000-7000-8000-000000000016")
attenuation Near { min_distance 0m; max_distance 10m;
  curve Gain { 0m => 0dB; 10m => -12dB; }
  curve LPF { 0m => 20kHz; 10m => 4kHz; }
}
@id("01900000-0000-7000-8000-000000000013")
snapshot Duck { priority 5; singleton true; target Sfx gain_db AddDb -3dB; }
@id("01900000-0000-7000-8000-000000000002")
audio Tone "tone.wav" { gain_db -6dB; priority 80; }
@id("01900000-0000-7000-8000-000000000014")
localization Japanese { locale "ja"; entry Tone => Tone; fallback "en"; }
@id("01900000-0000-7000-8000-000000000003")
event Ping { categories [Sfx]; output Master::SFX; root play Tone; }
@id("01900000-0000-7000-8000-000000000004")
event InlinePing { root audio "tone.wav" { gain_db -3dB; }; }
@id("01900000-0000-7000-8000-000000000005")
parameter Intensity: f32 { default 0.5; min 0; max 1; }
@id("01900000-0000-7000-8000-000000000006")
switch Surface: enum { Grass, Stone, }
@id("01900000-0000-7000-8000-000000000007")
event Choice { root switch Surface { Grass => play Tone; Stone => audio "tone.wav"; }; }
@id("01900000-0000-7000-8000-000000000008")
event Blended { root blend Intensity { curve EqualPower; release 7ms; 0 => play Tone; 1 => play Tone; }; }
@id("01900000-0000-7000-8000-000000000015")
event Scattered { root scatter { source play Tone; max_simultaneous 2; }; }
@id("01900000-0000-7000-8000-000000000019")
event ExternalWait { root external Dialogue { missing_policy Wait; timeout 10ms; gain_db -3dB; }; }
@id("01900000-0000-7000-8000-000000000020")
event ExternalFallback { root external Optional { missing_policy UseFallback; fallback audio "fallback.wav"; }; }
@id("01900000-0000-7000-8000-000000000021")
timeline CueLine {
  tempo 140;
  time_signature 4/4;
  track Main {
    audio "fallback.wav" at 1ms duration 1ms;
    marker "hit" at 2ms {
      action callback "subtitle";
      action trigger 42;
      action play Ping;
      action stop Ping fade 1ms;
      action pause Ping;
      action resume Ping;
      action parameter Intensity = 0.75;
      action ramp Intensity to 0.25 over 2ms;
      action switch Surface = Stone;
      action apply_snapshot Duck weight 0.5 fade 3ms;
      action release_snapshot Duck fade 4ms;
    }
  }
}
@id("01900000-0000-7000-8000-000000000022")
event TimelineEvent { root timeline CueLine; }
folder Footstep {
  defaults { gain_db -4dB; priority 70; }
  @id("01900000-0000-7000-8000-000000000017") audio FootTone "tone.wav";
  @id("01900000-0000-7000-8000-000000000018") event FootPing { root play FootTone; }
}
"#,
    )
    .unwrap();
    let wav_path = temp.path().join("media/tone.wav");
    let mut wav = hound::WavWriter::create(
        &wav_path,
        hound::WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )
    .unwrap();
    for sample in [0.25_f32, 0.5, -0.25, -0.5] {
        wav.write_sample(sample).unwrap()
    }
    wav.finalize().unwrap();
    let mut fallback_wav = hound::WavWriter::create(
        temp.path().join("media/fallback.wav"),
        hound::WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )
    .unwrap();
    for sample in [0.125_f32, -0.125] {
        fallback_wav.write_sample(sample).unwrap()
    }
    fallback_wav.finalize().unwrap();
    let manifest = ProjectManifest::load(&temp.path().join("Auralia.toml")).unwrap();
    let compiled = compile_project(temp.path(), &manifest).unwrap();
    assert!(
        compiled.diagnostics.is_empty(),
        "{:?}",
        compiled.diagnostics
    );
    assert_eq!(compiled.program.events.len(), 9);
    assert_eq!(compiled.program.controls.len(), 2);
    assert_eq!(compiled.program.localization.len(), 1);
    assert_eq!(compiled.program.attenuation.len(), 1);
    assert_eq!(compiled.program.timelines.len(), 1);
    assert_eq!(compiled.program.timelines[0].tempo[0].bpm, 140.0);
    assert_eq!(compiled.program.timelines[0].items.len(), 13);
    assert!(matches!(
        compiled.program.timelines[0].items[0].kind,
        TimelineItemKind::Play(_)
    ));
    assert!(matches!(
        compiled.program.timelines[0].items[1].kind,
        TimelineItemKind::Marker(_)
    ));
    assert!(matches!(
        compiled.program.timelines[0].items[2].kind,
        TimelineItemKind::Action(Action::EmitCallback(_))
    ));
    assert!(matches!(
        compiled.program.timelines[0].items[3].kind,
        TimelineItemKind::Action(Action::Trigger(42))
    ));
    assert!(matches!(
        compiled.program.timelines[0].items[4].kind,
        TimelineItemKind::Action(Action::Play(_))
    ));
    assert!(matches!(
        compiled.program.timelines[0].items[5].kind,
        TimelineItemKind::Action(Action::Stop {
            fade: TimeTick(1_000_000),
            ..
        })
    ));
    assert!(matches!(
        compiled.program.timelines[0].items[8].kind,
        TimelineItemKind::Action(Action::SetParameter { value: 0.75, .. })
    ));
    assert!(matches!(
        compiled.program.timelines[0].items[9].kind,
        TimelineItemKind::Action(Action::RampParameter {
            value: 0.25,
            duration: TimeTick(2_000_000),
            ..
        })
    ));
    assert!(matches!(
        compiled.program.timelines[0].items[10].kind,
        TimelineItemKind::Action(Action::SetSwitch { value: 1, .. })
    ));
    assert!(matches!(
        compiled.program.timelines[0].items[11].kind,
        TimelineItemKind::Action(Action::ApplySnapshot {
            weight: 0.5,
            fade: TimeTick(3_000_000),
            ..
        })
    ));
    assert!(matches!(
        compiled.program.timelines[0].items[12].kind,
        TimelineItemKind::Action(Action::ReleaseSnapshot {
            fade: TimeTick(4_000_000),
            ..
        })
    ));
    assert_eq!(
        compiled.program.attenuation[0].gain.evaluate(5_000),
        -6 * 256
    );
    assert!(compiled.program.nodes.iter().any(|node| matches!(
        node.payload,
        NodePayload::Blend1D {
            curve: BlendCurve::EqualPower,
            release: TimeTick(7_000_000),
            ..
        }
    )));
    let wait_root = compiled
        .program
        .events
        .iter()
        .find(|event| event.name == "ExternalWait")
        .unwrap()
        .root;
    assert!(matches!(
        compiled.program.nodes[wait_root.0 as usize].payload,
        NodePayload::ExternalSource {
            missing_policy: MissingPolicy::Wait,
            timeout: TimeTick(10_000_000),
            fallback: NodeIndex::INVALID,
            ..
        }
    ));
    let fallback_root = compiled
        .program
        .events
        .iter()
        .find(|event| event.name == "ExternalFallback")
        .unwrap()
        .root;
    let fallback = match compiled.program.nodes[fallback_root.0 as usize].payload {
        NodePayload::ExternalSource {
            missing_policy: MissingPolicy::UseFallback,
            fallback,
            ..
        } => fallback,
        ref payload => panic!("unexpected external fallback payload: {payload:?}"),
    };
    assert!(fallback.is_valid());
    assert_eq!(
        compiled.program.nodes[fallback.0 as usize].kind,
        NodeKind::AudioSource
    );
    let parameter_id = compiled
        .program
        .controls
        .iter()
        .find(|control| control.kind == ControlKind::Parameter)
        .unwrap()
        .resource_id;
    let switch_id = compiled
        .program
        .controls
        .iter()
        .find(|control| control.kind == ControlKind::Switch)
        .unwrap()
        .resource_id;
    let choice_id = compiled
        .program
        .events
        .iter()
        .find(|event| event.name == "Choice")
        .unwrap()
        .resource_id;
    assert_eq!(compiled.program.categories.len(), 1);
    assert_eq!(compiled.program.snapshots.len(), 1);
    assert_eq!(compiled.program.buses.len(), 2);
    assert_eq!(compiled.program.events[0].output_bus, BusIndex(1));
    assert_eq!(compiled.program.events[0].categories, [CategoryIndex(0)]);
    assert!(
        compiled
            .program
            .presentation
            .iter()
            .any(|entry| entry.display_name == "Sound Effects"
                && entry.tooltip == "Fixture category")
    );
    assert_eq!(compiled.program.media.len(), 2);
    assert!(
        compiled
            .program
            .exports
            .contains_key("Content::Footstep::FootPing")
    );
    let folder_audio = compiled
        .program
        .nodes
        .iter()
        .find(|node| {
            node.stable_identity
                == ResourceId::derive(
                    ProjectNamespaceId(
                        Uuid::parse_str("01900000-0000-7000-8000-000000000001").unwrap(),
                    ),
                    ObjectKind::Audio as u16,
                    AuthoringId(Uuid::parse_str("01900000-0000-7000-8000-000000000017").unwrap()),
                )
                .0
        })
        .unwrap();
    let folder_properties = &compiled.program.property_sets[folder_audio.property_set.0 as usize];
    assert_eq!(
        folder_properties.get(&PropertyId::GAIN_DB),
        Some(&PropertyValue::F32(-4.0))
    );
    assert_eq!(
        folder_properties.get(&PropertyId::PRIORITY),
        Some(&PropertyValue::U32(70))
    );
    let revision =
        project_revision(temp.path(), &manifest.source_files(temp.path()).unwrap()).unwrap();
    let bytes_a = build_bank(&compiled, &manifest, revision, "debug", "test").unwrap();
    let bytes_b = build_bank(&compiled, &manifest, revision, "debug", "test").unwrap();
    assert_eq!(bytes_a, bytes_b);

    let full_bank = Bank::parse(Arc::from(bytes_a.clone()), &core_supported_features()).unwrap();
    let audio_ir_entry = full_bank
        .entries
        .iter()
        .find(|entry| entry.resource_type == ResourceType::AudioIr)
        .unwrap();
    let audio_ir = Value::decode(full_bank.payload(audio_ir_entry.resource_id).unwrap()).unwrap();
    let audio_ir = audio_ir.as_map().unwrap();
    assert_eq!(
        audio_ir.get(&1).unwrap().as_text().unwrap(),
        "AuraliaAudioIrAsd1V1"
    );
    assert!(matches!(audio_ir.get(&2), Some(Value::Array(_))));
    assert!(matches!(audio_ir.get(&3), Some(Value::Map(_))));
    for required_table in [
        ResourceType::EventTable,
        ResourceType::PropertyTable,
        ResourceType::ParameterTable,
        ResourceType::CategoryTable,
        ResourceType::SnapshotTable,
        ResourceType::MixerTable,
        ResourceType::TimelineTable,
        ResourceType::MediaDescriptorTable,
        ResourceType::DspGraphTable,
        ResourceType::AttenuationTable,
        ResourceType::BindingTable,
        ResourceType::PresentationTable,
        ResourceType::LocalizationTable,
    ] {
        assert!(
            full_bank
                .entries
                .iter()
                .any(|entry| entry.resource_type == required_table),
            "missing {required_table:?}"
        );
    }
    let media_offset = full_bank
        .entries
        .iter()
        .find(|entry| entry.resource_type == ResourceType::Media)
        .unwrap()
        .payload_offset;
    let mut scheduler = IoScheduler::new(
        1,
        IoAlignment {
            offset: 1,
            size: 1,
            destination: 8,
        },
    )
    .unwrap();
    let mut driver = IoBankMountDriver::new(None);
    assert_eq!(driver.progress().stage, BankLoadingStage::FetchingIndex);
    assert_eq!(driver.progress().bytes_loaded, 0);
    assert_eq!(driver.progress().bytes_total, None);
    let mut issued = std::collections::VecDeque::from(driver.pump(&mut scheduler).unwrap());
    let mut physical_offsets = Vec::new();
    while let Some(read) = issued.pop_front() {
        physical_offsets.push(read.physical.offset);
        let source = &bytes_a[read.physical.offset as usize
            ..(read.physical.offset + read.physical.size as u64) as usize];
        unsafe {
            std::ptr::copy_nonoverlapping(source.as_ptr(), read.physical.destination, source.len());
        }
        issued.extend(
            driver
                .complete(
                    &mut scheduler,
                    read.physical.request,
                    IoCompletionResult::Ok,
                    read.physical.size,
                )
                .unwrap(),
        );
    }
    assert_eq!(driver.status(), IoBankMountStatus::Ready);
    let progress = driver.progress();
    assert_eq!(progress.stage, BankLoadingStage::Ready);
    assert_eq!(progress.bytes_total, Some(bytes_a.len() as u64));
    assert_eq!(progress.resources_ready, progress.resources_total.unwrap());
    assert!(progress.bytes_loaded < bytes_a.len() as u64);
    assert!(!physical_offsets.contains(&media_offset));
    let mounted_metadata = driver.metadata().unwrap();
    assert_eq!(mounted_metadata.program.events.len(), 9);
    assert_eq!(mounted_metadata.manifest.name, manifest.project.name);

    struct ImmediateProvider {
        bytes: Vec<u8>,
        runtime: *mut auralia::ffi::AuraliaRuntime,
        offsets: Vec<u64>,
        closes: u32,
    }
    unsafe extern "C" fn open_immediate(
        _user: *mut std::ffi::c_void,
        _locator: *const std::ffi::c_char,
        output: *mut u64,
    ) -> i32 {
        unsafe { *output = 1 };
        auralia::ffi::AURALIA_OK
    }
    unsafe extern "C" fn read_immediate(
        user: *mut std::ffi::c_void,
        _file: u64,
        offset: u64,
        size: u32,
        destination: *mut std::ffi::c_void,
        request: u64,
    ) -> i32 {
        let runtime = {
            let provider = unsafe { &mut *user.cast::<ImmediateProvider>() };
            let bytes = &provider.bytes[offset as usize..offset as usize + size as usize];
            unsafe {
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), destination.cast::<u8>(), bytes.len())
            };
            provider.offsets.push(offset);
            provider.runtime
        };
        assert_eq!(
            unsafe {
                auralia::ffi::auralia_io_complete(runtime, request, auralia::ffi::AURALIA_OK, size)
            },
            auralia::ffi::AURALIA_OK
        );
        auralia::ffi::AURALIA_OK
    }
    unsafe extern "C" fn cancel_immediate(_user: *mut std::ffi::c_void, _request: u64) -> i32 {
        auralia::ffi::AURALIA_OK
    }
    unsafe extern "C" fn close_immediate(user: *mut std::ffi::c_void, _file: u64) {
        unsafe { &mut *user.cast::<ImmediateProvider>() }.closes += 1;
    }

    let mut ffi_config = std::mem::MaybeUninit::<auralia::ffi::AuraliaRuntimeConfig>::uninit();
    assert_eq!(
        unsafe { auralia::ffi::auralia_runtime_config_init(ffi_config.as_mut_ptr()) },
        auralia::ffi::AURALIA_OK
    );
    let ffi_config = unsafe { ffi_config.assume_init() };
    let mut ffi_runtime = std::ptr::null_mut();
    assert_eq!(
        unsafe { auralia::ffi::auralia_runtime_create(&ffi_config, &mut ffi_runtime) },
        auralia::ffi::AURALIA_OK
    );
    let mut provider_context = ImmediateProvider {
        bytes: bytes_a.clone(),
        runtime: ffi_runtime,
        offsets: Vec::new(),
        closes: 0,
    };
    let provider = auralia::ffi::AuraliaIoProviderV1 {
        struct_size: std::mem::size_of::<auralia::ffi::AuraliaIoProviderV1>() as u32,
        offset_alignment: 1,
        size_alignment: 1,
        destination_alignment: 8,
        user: (&mut provider_context as *mut ImmediateProvider).cast(),
        open: Some(open_immediate),
        read_async: Some(read_immediate),
        cancel: Some(cancel_immediate),
        close: Some(close_immediate),
    };
    assert_eq!(
        unsafe { auralia::ffi::auralia_runtime_set_io_provider(ffi_runtime, &provider) },
        auralia::ffi::AURALIA_OK
    );
    let mut io_mount = 0;
    assert_eq!(
        unsafe {
            auralia::ffi::auralia_bank_mount_io(
                ffi_runtime,
                b"fixture.abank".as_ptr(),
                b"fixture.abank".len(),
                0,
                &mut io_mount,
            )
        },
        auralia::ffi::AURALIA_OK
    );
    let mut ffi_progress = auralia::ffi::AuraliaBankLoadingProgress {
        struct_size: std::mem::size_of::<auralia::ffi::AuraliaBankLoadingProgress>() as u32,
        stage: 0,
        bytes_loaded: 0,
        bytes_total: 0,
        resources_ready: 0,
        resources_total: 0,
        flags: 0,
        reserved: 0,
    };
    assert_eq!(
        unsafe {
            auralia::ffi::auralia_bank_mount_progress(ffi_runtime, io_mount, &mut ffi_progress)
        },
        auralia::ffi::AURALIA_OK
    );
    assert_eq!(ffi_progress.stage, BankLoadingStage::Ready as u32);
    assert!(ffi_progress.bytes_loaded < ffi_progress.bytes_total);
    let mut io_complete = false;
    let mut io_bank = 0;
    assert_eq!(
        unsafe {
            auralia::ffi::auralia_bank_mount_poll(
                ffi_runtime,
                io_mount,
                &mut io_complete,
                &mut io_bank,
            )
        },
        auralia::ffi::AURALIA_OK
    );
    assert!(io_complete);
    assert_ne!(io_bank, 0);
    assert!(!provider_context.offsets.contains(&media_offset));
    let mut media_ready = true;
    assert_eq!(
        unsafe { auralia::ffi::auralia_bank_media_ready(ffi_runtime, io_bank, &mut media_ready,) },
        auralia::ffi::AURALIA_OK
    );
    assert!(!media_ready);
    assert_eq!(
        unsafe { auralia::ffi::auralia_bank_prepare_all_media(ffi_runtime, io_bank) },
        auralia::ffi::AURALIA_OK
    );
    assert!(provider_context.offsets.contains(&media_offset));
    assert_eq!(
        unsafe { auralia::ffi::auralia_bank_media_ready(ffi_runtime, io_bank, &mut media_ready,) },
        auralia::ffi::AURALIA_OK
    );
    assert!(media_ready);
    let mut io_event = 0;
    assert_eq!(
        unsafe { auralia::ffi::auralia_event_play_default(ffi_runtime, io_bank, &mut io_event,) },
        auralia::ffi::AURALIA_OK
    );
    let mut io_output = [0.0_f32; 8];
    assert_eq!(
        unsafe {
            auralia::ffi::auralia_runtime_render(
                ffi_runtime,
                4,
                io_output.as_mut_ptr(),
                io_output.len(),
            )
        },
        auralia::ffi::AURALIA_OK
    );
    assert!(io_output.iter().any(|sample| *sample != 0.0));
    assert_eq!(
        unsafe { auralia::ffi::auralia_bank_unload(ffi_runtime, io_bank) },
        auralia::ffi::AURALIA_OK
    );
    assert_eq!(provider_context.closes, 1);
    unsafe { auralia::ffi::auralia_runtime_destroy(ffi_runtime) };

    let bank = Bank::parse(Arc::from(bytes_a), &core_supported_features()).unwrap();
    let artifact = load_bank(&bank).unwrap();
    assert_eq!(artifact.media[0].frames.as_ref(), [0.25, 0.5, -0.25, -0.5]);

    let mut opus_compiled = compiled.clone();
    opus_compiled.program.media[0].encoding = MediaEncoding::Opus;
    let opus_bytes = build_bank(&opus_compiled, &manifest, revision, "debug", "test").unwrap();
    let opus_bank = Bank::parse(Arc::from(opus_bytes), &core_supported_features()).unwrap();
    let opus_artifact = load_bank(&opus_bank).unwrap();
    assert_eq!(opus_artifact.media[0].frames.len(), 4);
    assert!(
        opus_artifact.media[0]
            .frames
            .iter()
            .all(|sample| sample.is_finite())
    );

    let mut config = RuntimeConfig::default();
    config.max_event_instances = 4;
    config.max_snapshot_instances = 2;
    config.max_bank_handles = 2;
    config.critical_callback_capacity = 8;
    let mut runtime = Runtime::new(config).unwrap();
    let control = runtime.control();
    let event = artifact.program.default_entry.unwrap();
    let mounted = control
        .mount_program(
            artifact.logical_bank_id,
            0,
            artifact.program,
            artifact.media,
        )
        .unwrap();
    let prepared = control.event_create(mounted, choice_id).unwrap();
    assert!(
        control
            .event_set_parameter(prepared, parameter_id, 2.0)
            .is_ok()
    );
    assert!(control.event_set_switch(prepared, switch_id, 1).is_ok());
    assert!(control.event_set_switch(prepared, switch_id, 2).is_err());
    assert!(
        control
            .event_set_parameter(prepared, switch_id, 0.0)
            .is_err()
    );
    control.event_play(mounted, event).unwrap();
    let mut output = [0.0_f32; 8];
    runtime.render(4, &mut output).unwrap();
    let gain = 10.0_f32.powf(-9.0 / 20.0);
    assert!((output[0] - 0.25 * gain).abs() < 1e-6);
}
