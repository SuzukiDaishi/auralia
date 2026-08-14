use auralia::{
    bank::{Bank, BankFlags, ResourceType, core_supported_features},
    bindings::{BindingTarget, generate_bindings},
    editor::EditorProject,
    midi::MidiSource,
    project::ProjectManifest,
    runtime::{Runtime, RuntimeConfig},
    runtime_bank::BankExportKind,
    scaffold::create_project,
    toolchain::{build_project, check_project, format_project},
};
use std::{fs, sync::Arc};

#[test]
fn cargo_project_generator_is_immediately_buildable_and_self_playable() {
    let temporary = tempfile::tempdir().unwrap();
    let created = create_project(temporary.path(), "DemoAudio").unwrap();
    assert!(created.root.join("Cargo.toml").is_file());
    assert!(created.root.join("Auralia.toml").is_file());
    assert_eq!(
        created.demo_bank.bank_path,
        created
            .root
            .join("target/auralia/desktop/default.abank")
            .canonicalize()
            .unwrap_or_else(|_| created.root.join("target/auralia/desktop/default.abank"))
    );
    let bytes: Arc<[u8]> = fs::read(&created.demo_bank.bank_path).unwrap().into();
    let bank = Bank::parse(bytes.clone(), &core_supported_features()).unwrap();
    assert!(bank.flags.contains(BankFlags::STANDALONE));
    assert!(bank.flags.contains(BankFlags::SELF_PLAYABLE));
    assert_eq!(bank.manifest.name, "default");
    assert_eq!(bank.manifest.build_profile, "desktop");
    assert_eq!(bank.manifest.exports.len(), 1);
    bank.verify_all_payloads().unwrap();
    let midi_entry = bank
        .entries
        .iter()
        .find(|entry| entry.resource_type == ResourceType::ImportedEventStream)
        .expect("scaffold Bank contains its declared MIDI stream");
    let midi = MidiSource::decode_aem1(bank.payload(midi_entry.resource_id).unwrap()).unwrap();
    assert_eq!(midi.ppq, 960);

    let opened = EditorProject::open(&created.root).unwrap();
    assert_eq!(opened.manifest().project.name, "DemoAudio");
    assert_eq!(opened.language_service().diagnostics().len(), 0);
    assert_eq!(format_project(&created.root, true).unwrap(), 0);
    assert_eq!(
        check_project(&created.root)
            .unwrap()
            .compiled
            .diagnostics
            .len(),
        0
    );
    assert!(
        build_project(&created.root, Some("web"), None, None)
            .unwrap()
            .bank_path
            .ends_with("target/auralia/web/default.abank")
    );

    let mut runtime = Runtime::new(RuntimeConfig::default()).unwrap();
    let runtime_bank = runtime.open_bank_memory(bytes).unwrap();
    assert_eq!(runtime_bank.exports()[0].kind, BankExportKind::Event);
    let playing = runtime_bank.play(&runtime_bank.exports()[0].name).unwrap();
    assert!(playing.is_valid());
    let mut output = vec![0.0_f32; 512];
    runtime.render(256, &mut output).unwrap();
    assert!(output.iter().any(|sample| sample.abs() > 0.0001));
}

#[test]
fn canonical_nested_manifest_and_generated_bindings_are_deterministic() {
    let temporary = tempfile::tempdir().unwrap();
    let created = create_project(temporary.path(), "BindingDemo").unwrap();
    let manifest = ProjectManifest::load(&created.root.join("Auralia.toml")).unwrap();
    assert_eq!(manifest.source_roots, [std::path::PathBuf::from("audio")]);
    assert_eq!(
        manifest.media_roots,
        [
            std::path::PathBuf::from("media/audio"),
            std::path::PathBuf::from("media/midi")
        ]
    );
    assert_eq!(manifest.build.default_profile, "desktop");
    assert_eq!(manifest.build.default_bank, "Main");
    let checked = check_project(&created.root).unwrap();
    for target in [
        BindingTarget::Rust,
        BindingTarget::C,
        BindingTarget::CSharp,
        BindingTarget::TypeScript,
    ] {
        let first = generate_bindings(&checked.compiled.program, target);
        assert_eq!(first, generate_bindings(&checked.compiled.program, target));
        assert!(first.contains("CONTENT_PLAYDEMO"));
    }
}

#[test]
fn runtime_modules_do_not_import_authoring_layers() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let forbidden = [
        "crate::compiler",
        "crate::editor",
        "crate::lsp",
        "crate::migration",
        "crate::project",
        "crate::scaffold",
        "crate::semantic",
        "crate::syntax",
        "crate::toolchain",
    ];
    let mut files = vec![root.join("src/runtime_bank.rs")];
    files.extend(
        fs::read_dir(root.join("src/runtime"))
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|value| value == "rs")),
    );
    for path in files {
        let source = fs::read_to_string(&path).unwrap();
        for needle in forbidden {
            assert!(
                !source.contains(needle),
                "{} imports {needle}",
                path.display()
            );
        }
    }
}
