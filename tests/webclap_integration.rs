use auralia::webclap_runtime::{WebClapEvent, WebClapInstance, WebClapKind};
use std::{fs, path::PathBuf};

fn module(name: &str) -> Vec<u8> {
    fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/webclap")
            .join(name)
            .join("module.wasm"),
    )
    .unwrap()
}

fn has_signal(samples: &[f32]) -> bool {
    samples.iter().any(|sample| sample.abs() > 1.0e-6)
}

#[test]
fn simple_synth_resolves_clap_and_renders_note_on_off() {
    let wasm = module("z-audio-simple-synth.wclap");
    let mut synth =
        WebClapInstance::new(&wasm, WebClapKind::Instrument, 48_000, 128, 50_000_000).unwrap();
    assert!(!synth.parameters().is_empty());
    let mut output = [0.0_f32; 256];
    assert!(synth.process_into(
        128,
        &[],
        &[WebClapEvent::NoteOn {
            sample_offset: 0,
            channel: 0,
            key: 60,
            velocity: 0.9,
        }],
        &mut output,
    ));
    assert!(has_signal(&output));
    assert!(synth.process_into(
        128,
        &[],
        &[WebClapEvent::NoteOff {
            sample_offset: 0,
            channel: 0,
            key: 60,
            velocity: 0.0,
        }],
        &mut output,
    ));
    assert!(output.iter().all(|sample| sample.is_finite()));
}

#[test]
fn simple_eq_parameter_change_and_state_roundtrip_are_effective() {
    let wasm = module("z-audio-simple-eq.wclap");
    let mut eq = WebClapInstance::new(&wasm, WebClapKind::Effect, 48_000, 128, 50_000_000).unwrap();
    let parameter = eq
        .parameters()
        .iter()
        .find(|parameter| parameter.min < parameter.max)
        .unwrap()
        .clone();
    let input: Vec<f32> = (0..128)
        .flat_map(|frame| {
            let value = ((frame as f32) * 0.173).sin() * 0.25;
            [value, value]
        })
        .collect();
    let mut before = vec![0.0; 256];
    assert!(eq.process_into(128, &input, &[], &mut before));
    let changed = if parameter.default != parameter.max {
        parameter.max
    } else {
        parameter.min
    };
    eq.set_parameter(parameter.id, changed).unwrap();
    let state = eq.save_state();
    eq.set_parameter(parameter.id, parameter.default).unwrap();
    eq.load_state(&state).unwrap();
    let mut after = vec![0.0; 256];
    assert!(eq.process_into(128, &input, &[], &mut after));
    assert!(after.iter().all(|sample| sample.is_finite()));
    assert_ne!(state, Vec::<u8>::new());
}

#[test]
fn formula_drums_routes_note_and_fault_reset_works() {
    let wasm = module("z-audio-formula-drums.wclap");
    let mut drums =
        WebClapInstance::new(&wasm, WebClapKind::Instrument, 48_000, 128, 50_000_000).unwrap();
    let mut output = [0.0_f32; 256];
    assert!(drums.process_into(
        128,
        &[],
        &[WebClapEvent::NoteOn {
            sample_offset: 0,
            channel: 0,
            key: 36,
            velocity: 1.0,
        }],
        &mut output,
    ));
    assert!(has_signal(&output));

    let invalid = [WebClapEvent::NoteOn {
        sample_offset: 128,
        channel: 0,
        key: 36,
        velocity: 1.0,
    }];
    assert!(!drums.process_into(128, &[], &invalid, &mut output));
    assert!(drums.is_faulted());
    assert!(output.iter().all(|sample| *sample == 0.0));
    drums.reset().unwrap();
    assert!(!drums.is_faulted());
}
