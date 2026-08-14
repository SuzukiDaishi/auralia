use auralia::wasm::{WasmEvent, WasmPluginInstance, WasmPluginKind, WasmTransportState};

fn module(process_body: &str) -> Vec<u8> {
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
    put_u32(40, 1);
    put_u32(44, 1);
    let escaped = layout
        .iter()
        .map(|byte| format!("\\{byte:02x}"))
        .collect::<String>();
    wat::parse_str(format!(
        r#"(module
          (memory (export "memory") 1)
          (data (i32.const 0) "{escaped}")
          (func (export "auralia_abi_version") (result i32) i32.const 1)
          (func (export "auralia_plugin_kind") (result i32) i32.const 1)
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
fn wasm_audio_and_event_stream_roundtrip() {
    let wasm = module(
        r#"
        i32.const 256 i32.const 128 local.get 1 i32.const 4 i32.mul memory.copy
        i32.const 512 i32.const 384 i32.const 32 memory.copy
        i32.const 640 i32.const 1 i32.store
        i32.const 0"#,
    );
    let mut plugin = WasmPluginInstance::new(&wasm, 48_000, 8, 1, 1, 100_000).unwrap();
    assert_eq!(plugin.kind(), WasmPluginKind::AudioEffect);
    let event = WasmEvent {
        event_type: 1,
        flags: 0,
        sample_offset: 2,
        note_or_target_id: 7,
        value0: 69.0,
        value1: 0.75,
        id: 3,
    };
    let output = plugin.process(4, &[0.25, 0.5, -0.25, -0.5], &[event]);
    assert!(!output.faulted);
    assert_eq!(output.audio_planar, [0.25, 0.5, -0.25, -0.5]);
    assert_eq!(output.events, [event]);
}

#[test]
fn wasm_trap_and_invalid_output_count_fault_with_effect_bypass() {
    let trap = module("unreachable");
    let mut plugin = WasmPluginInstance::new(&trap, 48_000, 8, 1, 1, 100_000).unwrap();
    let input = [0.25, -0.25];
    let output = plugin.process(2, &input, &[]);
    assert!(output.faulted);
    assert_eq!(output.audio_planar, input);
    assert!(plugin.is_faulted());

    let overflow = module("i32.const 640 i32.const 5 i32.store i32.const 0");
    let mut plugin = WasmPluginInstance::new(&overflow, 48_000, 8, 1, 1, 100_000).unwrap();
    let output = plugin.process(2, &input, &[]);
    assert!(output.faulted);
    assert_eq!(output.audio_planar, input);
}

#[test]
fn wasm_memory_growth_during_process_faults() {
    let grow = module("i32.const 1 memory.grow drop i32.const 0");
    let mut plugin = WasmPluginInstance::new(&grow, 48_000, 8, 1, 1, 100_000).unwrap();
    assert!(plugin.process(1, &[0.5], &[]).faulted);
}

#[test]
fn wasm_transport_state_is_written_before_process() {
    let mut wasm_layout = [0_u8; 96];
    let mut put_u32 = |offset: usize, value: u32| {
        wasm_layout[offset..offset + 4].copy_from_slice(&value.to_le_bytes())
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
    put_u32(40, 1);
    put_u32(44, 1);
    put_u32(72, 648);
    let escaped = wasm_layout
        .iter()
        .map(|byte| format!("\\{byte:02x}"))
        .collect::<String>();
    let wasm = wat::parse_str(format!(
        r#"(module
          (memory (export "memory") 1)
          (data (i32.const 0) "{escaped}")
          (func (export "auralia_abi_version") (result i32) i32.const 1)
          (func (export "auralia_plugin_kind") (result i32) i32.const 1)
          (func (export "auralia_create") (result i32) i32.const 1)
          (func (export "auralia_destroy") (param i32))
          (func (export "auralia_prepare") (param i32 i32 i32 i32 i32) (result i32) i32.const 0)
          (func (export "auralia_layout_ptr") (param i32) (result i32) i32.const 0)
          (func (export "auralia_process") (param i32 i32 i32) (result i32)
            i32.const 648 i64.load i64.const 1234 i64.ne if unreachable end
            i32.const 656 i64.load i64.const 77 i64.ne if unreachable end
            i32.const 664 f64.load f64.const 98.5 f64.ne if unreachable end
            i32.const 672 i32.load i32.const 7 i32.ne if unreachable end
            i32.const 676 i32.load i32.const 8 i32.ne if unreachable end
            i32.const 680 i32.load i32.const 5 i32.ne if unreachable end
            i32.const 684 i32.load i32.const 0 i32.ne if unreachable end
            i32.const 256 i32.const 128 local.get 1 i32.const 4 i32.mul memory.copy
            i32.const 640 i32.const 0 i32.store
            i32.const 0)
          (func (export "auralia_reset") (param i32)))"#
    ))
    .unwrap();
    let mut plugin = WasmPluginInstance::new(&wasm, 48_000, 8, 1, 1, 100_000).unwrap();
    let input = [0.25, 0.5, -0.25, -0.5];
    let mut audio = [0.0_f32; 4];
    let mut events = [WasmEvent::default(); 4];
    let status = plugin.process_into_with_transport(
        4,
        &input,
        &[],
        WasmTransportState {
            runtime_sample_start: 1234,
            event_local_sample_start: 77,
            tempo_bpm: 98.5,
            time_sig_num: 7,
            time_sig_den: 8,
            flags: 5,
        },
        &mut audio,
        &mut events,
    );
    assert!(!status.faulted);
    assert_eq!(audio, input);
}

#[test]
fn invalid_wasm_transport_state_faults_safely() {
    let wasm = module("i32.const 0");
    let mut plugin = WasmPluginInstance::new(&wasm, 48_000, 8, 1, 1, 100_000).unwrap();
    let input = [0.25];
    let mut audio = [0.0_f32; 1];
    let mut events = [WasmEvent::default(); 4];
    let status = plugin.process_into_with_transport(
        1,
        &input,
        &[],
        WasmTransportState {
            tempo_bpm: f64::NAN,
            ..WasmTransportState::default()
        },
        &mut audio,
        &mut events,
    );
    assert!(status.faulted);
    assert_eq!(audio, input);
}
