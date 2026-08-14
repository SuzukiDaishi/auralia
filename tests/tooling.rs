use auralia::{
    asd1::Value,
    capture::{CaptureRecord, CaptureWriter, read_capture},
    ids::{AuthoringId, ProjectNamespaceId, ResourceId},
    live::{ConnectionState, Frame, LiveSession, MessageType},
    lsp::LspIndex,
    migration::migrate_project,
    project::file_hash,
    property::PropertyId,
    query::{Comparison, QueryValue, parse_query},
    semantic::{
        PropertyMatrixRow, PropertyPromotionRow, SemanticOperation, SemanticTransaction,
        preview_property_promotion, property_matrix_numeric_transaction,
    },
    symbols::{SymbolRecord, read_asym, write_asym},
    syntax::LosslessCst,
};
use std::{collections::BTreeMap, fs, io::Cursor, path::PathBuf, str::FromStr};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[test]
fn semantic_transaction_is_lossless_multifile_and_conflict_checked() {
    let temp = tempfile::tempdir().unwrap();
    let first = PathBuf::from("first.aur");
    let second = PathBuf::from("second.aur");
    let first_source = r#"auralia "0.4";
workunit First { domain Content; mount ""; }
// OldTone remains in this comment.
@display("Old Display")
@id("01900000-0000-7000-8000-000000000001") audio OldTone "tone.wav";
"#;
    let second_source = r#"auralia "0.4";
workunit Second { domain Content; mount ""; }
@id("01900000-0000-7000-8000-000000000002") event PlayIt { root play OldTone; }
"#;
    fs::write(temp.path().join(&first), first_source).unwrap();
    fs::write(temp.path().join(&second), second_source).unwrap();
    let hashes = BTreeMap::from([
        (
            first.clone(),
            hex(&file_hash(&temp.path().join(&first)).unwrap()),
        ),
        (
            second.clone(),
            hex(&file_hash(&temp.path().join(&second)).unwrap()),
        ),
    ]);
    SemanticTransaction {
        base_revision: "fixture".into(),
        touched_file_hashes: hashes,
        operations: vec![
            SemanticOperation::RenameSymbol {
                path: first.clone(),
                old: "OldTone".into(),
                new: "NewTone".into(),
            },
            SemanticOperation::SetDisplayName {
                path: first.clone(),
                symbol: "NewTone".into(),
                value: "New Display".into(),
            },
            SemanticOperation::RenameSymbol {
                path: second.clone(),
                old: "OldTone".into(),
                new: "NewTone".into(),
            },
        ],
        author: "test".into(),
        reason: "rename".into(),
    }
    .prepare(temp.path())
    .unwrap()
    .commit()
    .unwrap();

    let first_after = fs::read_to_string(temp.path().join(&first)).unwrap();
    let second_after = fs::read_to_string(temp.path().join(&second)).unwrap();
    assert!(first_after.contains("// OldTone remains in this comment."));
    assert!(first_after.contains("audio NewTone"));
    assert_eq!(first_after.matches("@display(").count(), 1);
    assert!(first_after.contains("@display(\"New Display\")"));
    assert!(second_after.contains("play NewTone"));
    assert_eq!(
        LosslessCst::parse(first_after).roundtrip(),
        fs::read_to_string(temp.path().join(&first)).unwrap()
    );

    let current_hash = hex(&file_hash(&temp.path().join(&first)).unwrap());
    let prepared = SemanticTransaction {
        base_revision: "fixture-2".into(),
        touched_file_hashes: BTreeMap::from([(first.clone(), current_hash)]),
        operations: vec![SemanticOperation::SetDisplayName {
            path: first.clone(),
            symbol: "NewTone".into(),
            value: "Conflicted".into(),
        }],
        author: "test".into(),
        reason: "conflict".into(),
    }
    .prepare(temp.path())
    .unwrap();
    fs::write(temp.path().join(&first), "external change").unwrap();
    assert!(prepared.commit().is_err());
    assert_eq!(
        fs::read_to_string(temp.path().join(&first)).unwrap(),
        "external change"
    );
}

#[test]
fn symbols_capture_live_and_query_contracts_roundtrip() {
    let temp = tempfile::tempdir().unwrap();
    let namespace = ProjectNamespaceId::from_str("01900000-0000-7000-8000-000000000010")
        .unwrap()
        .validate_v7()
        .unwrap();
    let author = AuthoringId::from_str("01900000-0000-7000-8000-000000000011")
        .unwrap()
        .validate_v7()
        .unwrap();
    let resource = ResourceId::derive(namespace, 3, author);
    let asym = temp.path().join("fixture.asym");
    let mut symbols = vec![SymbolRecord {
        resource_id: resource,
        authoring_id: author,
        source_path: "audio/main.aur".into(),
        byte_start: 10,
        byte_end: 20,
        symbol_name: "Ping".into(),
        display_name: "Ping".into(),
        workunit: "Main".into(),
    }];
    write_asym(&asym, namespace, &mut symbols).unwrap();
    let (decoded_namespace, decoded_symbols) = read_asym(&asym).unwrap();
    assert_eq!(decoded_namespace, namespace);
    assert_eq!(decoded_symbols.len(), 1);
    assert_eq!(decoded_symbols[0].resource_id, resource);

    let mut bytes = Vec::new();
    {
        let mut writer = CaptureWriter::new(&mut bytes, 0x1234).unwrap();
        writer
            .append(&CaptureRecord {
                record_type: 1,
                flags: 0,
                runtime_sample_time: 32,
                payload: Value::Map(BTreeMap::from([(1, Value::Text("config".into()))])),
            })
            .unwrap();
        writer
            .append(&CaptureRecord {
                record_type: 0x8000,
                flags: 1,
                runtime_sample_time: 64,
                payload: Value::U64(9),
            })
            .unwrap();
        writer.flush().unwrap();
    }
    let (namespace_hash, records) = read_capture(Cursor::new(&bytes)).unwrap();
    assert_eq!(namespace_hash, 0x1234);
    assert_eq!(records.len(), 2);
    let truncated = &bytes[..bytes.len() - 2];
    let (_, preceding) = read_capture(Cursor::new(truncated)).unwrap();
    assert_eq!(preceding.len(), 1);

    let frame = Frame {
        message_type: MessageType::TuningSet,
        sequence: 7,
        payload: Value::F32(-3.0),
    };
    let decoded = Frame::decode(&frame.encode().unwrap()).unwrap();
    assert_eq!(decoded.message_type, MessageType::TuningSet);
    assert_eq!(decoded.sequence, 7);
    assert_eq!(decoded.payload, Value::F32(-3.0));

    let mut live = LiveSession::new(namespace, [7; 16]).unwrap();
    live.authenticate(namespace, [7; 16]).unwrap();
    live.ready();
    live.tuning.insert((resource, PropertyId::GAIN_DB), -3.0);
    live.solo.insert(resource, true);
    live.disconnect();
    assert_eq!(live.state, ConnectionState::Disconnected);
    assert!(live.tuning.is_empty() && live.solo.is_empty());

    let terms = parse_query("type:Event cpu>=2.5 -locale:ja").unwrap();
    assert_eq!(terms.len(), 3);
    assert_eq!(terms[1].comparison, Comparison::Ge);
    assert_eq!(terms[1].value, QueryValue::Number(2.5));
    assert!(terms[2].negated);
}

#[test]
fn property_matrix_keeps_direct_edits_local_and_previews_folder_promotion() {
    let temp = tempfile::tempdir().unwrap();
    let path = PathBuf::from("footsteps.aur");
    fs::write(
        temp.path().join(&path),
        r#"auralia "0.4";
workunit Footsteps { domain Content; mount "SFX"; }
folder Footstep {
    defaults { priority 50; }
    audio Grass "grass.wav";
    audio Metal "metal.wav" { priority 60; };
    audio Snow "snow.wav";
}
"#,
    )
    .unwrap();

    let rows = vec![
        PropertyMatrixRow {
            path: path.clone(),
            symbol: "Grass".into(),
            effective_static: 50.0,
        },
        PropertyMatrixRow {
            path: path.clone(),
            symbol: "Metal".into(),
            effective_static: 60.0,
        },
    ];
    property_matrix_numeric_transaction(
        temp.path(),
        "matrix-1",
        &rows,
        PropertyId::PRIORITY,
        "+=10",
        "test",
        "bulk edit",
    )
    .unwrap()
    .prepare(temp.path())
    .unwrap()
    .commit()
    .unwrap();

    let edited = fs::read_to_string(temp.path().join(&path)).unwrap();
    assert!(edited.contains("audio Grass \"grass.wav\" { priority 60; };"));
    assert!(edited.contains("audio Metal \"metal.wav\" { priority 70; };"));
    assert!(edited.contains("audio Snow \"snow.wav\";"));

    let preview = preview_property_promotion(
        "Content::SFX::Footstep",
        &[
            PropertyPromotionRow {
                logical_path: "Content::SFX::Footstep::Grass".into(),
                selected: true,
                local_override: Some(60.0),
            },
            PropertyPromotionRow {
                logical_path: "Content::SFX::Footstep::Metal".into(),
                selected: true,
                local_override: Some(70.0),
            },
            PropertyPromotionRow {
                logical_path: "Content::SFX::Footstep::Snow".into(),
                selected: false,
                local_override: None,
            },
        ],
        70.0,
    )
    .unwrap();
    assert_eq!(preview.selected_count, 2);
    assert_eq!(preview.extra_unselected, ["Content::SFX::Footstep::Snow"]);
    assert_eq!(
        preview.redundant_overrides,
        ["Content::SFX::Footstep::Metal"]
    );

    let current_hash = hex(&file_hash(&temp.path().join(&path)).unwrap());
    SemanticTransaction {
        base_revision: "matrix-2".into(),
        touched_file_hashes: BTreeMap::from([(path.clone(), current_hash)]),
        operations: vec![SemanticOperation::SetFolderDefault {
            path: path.clone(),
            folder: "Footstep".into(),
            property: "priority".into(),
            value: "70".into(),
        }],
        author: "test".into(),
        reason: "confirmed promotion".into(),
    }
    .prepare(temp.path())
    .unwrap()
    .commit()
    .unwrap();
    let promoted = fs::read_to_string(temp.path().join(path)).unwrap();
    assert!(promoted.contains("defaults { priority 70; }"), "{promoted}");
}

#[test]
fn migration_emits_reviewable_atomic_transaction_before_applying() {
    let temp = tempfile::tempdir().unwrap();
    fs::create_dir(temp.path().join("audio")).unwrap();
    fs::write(
        temp.path().join("Auralia.toml"),
        r#"source_roots = ["audio"]
[project]
name = "Migration"
namespace = "01900000-0000-7000-8000-000000000099"
language = "0.3"
authoring_sample_rate = 48000
"#,
    )
    .unwrap();
    fs::write(
        temp.path().join("audio/main.aur"),
        r#"auralia "0.3";
workunit Main { domain Content; mount ""; }
"#,
    )
    .unwrap();

    let (root, transaction) = migrate_project(temp.path(), "0.4").unwrap();
    assert_eq!(root, temp.path().canonicalize().unwrap());
    assert_eq!(transaction.operations.len(), 2);
    assert!(
        fs::read_to_string(temp.path().join("Auralia.toml"))
            .unwrap()
            .contains("language = \"0.3\"")
    );
    transaction.prepare(&root).unwrap().commit().unwrap();
    assert!(
        fs::read_to_string(temp.path().join("Auralia.toml"))
            .unwrap()
            .contains("language = \"0.4\"")
    );
    assert!(
        fs::read_to_string(temp.path().join("audio/main.aur"))
            .unwrap()
            .starts_with("auralia \"0.4\";")
    );
}

#[test]
fn lsp_index_shares_registry_navigation_rename_and_id_repairs() {
    use auralia::project::ProjectManifest;

    let temp = tempfile::tempdir().unwrap();
    fs::create_dir(temp.path().join("audio")).unwrap();
    fs::create_dir(temp.path().join("media")).unwrap();
    fs::write(temp.path().join("media/tone.wav"), []).unwrap();
    fs::write(
        temp.path().join("Auralia.toml"),
        r#"source_roots = ["audio"]
media_roots = ["media"]
[project]
name = "LSP"
namespace = "01900000-0000-7000-8000-000000000088"
language = "0.4"
authoring_sample_rate = 48000
"#,
    )
    .unwrap();
    fs::write(
        temp.path().join("audio/first.aur"),
        r#"auralia "0.4";
workunit First { domain Content; mount ""; }
@id("01900000-0000-7000-8000-000000000081") audio OldTone "tone.wav";
parameter Intensity:f32 { default 0.5; min 0; max 1; }
"#,
    )
    .unwrap();
    fs::write(
        temp.path().join("audio/second.aur"),
        r#"auralia "0.4";
workunit Second { domain Content; mount ""; }
// OldTone in a comment is not a reference.
@id("01900000-0000-7000-8000-000000000081") event PlayIt { root play OldTone; }
"#,
    )
    .unwrap();

    let manifest = ProjectManifest::load(&temp.path().join("Auralia.toml")).unwrap();
    let index = LspIndex::build(temp.path(), &manifest).unwrap();
    assert_eq!(
        index
            .diagnostics()
            .iter()
            .filter(|diagnostic| diagnostic.code == "AUR1211")
            .count(),
        2
    );
    assert!(
        index
            .diagnostics()
            .iter()
            .any(|diagnostic| diagnostic.code == "AUR1212")
    );
    assert_eq!(
        index.go_to_definition("OldTone").unwrap().path,
        PathBuf::from("audio/first.aur")
    );
    assert_eq!(index.references("OldTone").len(), 1);
    assert!(
        index
            .property_completions()
            .iter()
            .any(|item| item.label == "gain_db")
    );
    assert_eq!(index.media_completions()[0].label, "tone.wav");
    assert_eq!(
        index.hover_property(PropertyId::GAIN_DB).unwrap().unit,
        Some("db".into())
    );
    assert_eq!(index.authoring_id_code_actions().len(), 3);

    index
        .rename_symbol_transaction("OldTone", "NewTone", "test")
        .unwrap()
        .prepare(temp.path())
        .unwrap()
        .commit()
        .unwrap();
    let first = fs::read_to_string(temp.path().join("audio/first.aur")).unwrap();
    let second = fs::read_to_string(temp.path().join("audio/second.aur")).unwrap();
    assert!(first.contains("audio NewTone"));
    assert!(second.contains("play NewTone"));
    assert!(second.contains("// OldTone in a comment"));
}
