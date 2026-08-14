#![cfg(feature = "authoring")]

use auralia::{
    compiler::compile_project,
    ir::{NodeKind, PluginAbi},
    project::ProjectManifest,
    toolchain::{build_all_projects, build_project_named},
};
use std::{fs, path::Path};

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn fixture_project() -> tempfile::TempDir {
    let temporary = tempfile::tempdir().unwrap();
    fs::create_dir_all(temporary.path().join("audio")).unwrap();
    fs::create_dir_all(temporary.path().join("plugins")).unwrap();
    fs::write(
        temporary.path().join("Cargo.toml"),
        "[package]\nname='webclap-bank-fixture'\nversion='0.1.0'\n",
    )
    .unwrap();
    fs::write(
        temporary.path().join("Auralia.toml"),
        r#"source_roots=["audio"]
[plugins]
roots={ local="plugins" }
[project]
name="WebClapBanks"
namespace="01900000-0000-7000-8000-000000000001"
language="0.4"
authoring_sample_rate=48000
[build]
default_profile="desktop"
default_bank="Music"
"#,
    )
    .unwrap();
    copy_tree(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/webclap/z-audio-simple-synth.wclap")
            .as_path(),
        &temporary.path().join("plugins/z-audio-simple-synth.wclap"),
    );
    fs::write(
        temporary.path().join("audio/main.aur"),
        r#"auralia "0.4";
workunit Music { domain Music; mount ""; }
@id("01900000-0000-7000-8000-000000000010")
plugin SimpleSynth "@local/z-audio-simple-synth.wclap";
@id("01900000-0000-7000-8000-000000000011")
instrument Lead { processor SimpleSynth; gain_db -3dB; }
@id("01900000-0000-7000-8000-000000000012")
event LeadNote { root play Lead; }
bank Music { default LeadNote; export LeadNote; export Lead; }
bank Preview { default LeadNote; export LeadNote; }
"#,
    )
    .unwrap();
    temporary
}

#[test]
fn compiler_lowers_webclap_instrument_and_declared_banks() {
    let temporary = fixture_project();
    let manifest = ProjectManifest::load(&temporary.path().join("Auralia.toml")).unwrap();
    let compiled = compile_project(temporary.path(), &manifest).unwrap();
    assert!(compiled.diagnostics.is_empty());
    assert_eq!(compiled.program.plugins.len(), 1);
    assert_eq!(compiled.program.plugins[0].abi, PluginAbi::WebClapLegacy0);
    assert_eq!(compiled.plugin_modules.len(), 1);
    assert!(
        compiled
            .program
            .nodes
            .iter()
            .any(|node| node.kind == NodeKind::Instrument)
    );
    assert_eq!(compiled.banks.len(), 2);
    assert_eq!(compiled.banks[0].name, "Music");
    assert_eq!(compiled.banks[0].exports.len(), 2);
}

#[test]
fn cli_toolchain_builds_one_or_all_declared_banks() {
    let temporary = fixture_project();
    let one = build_project_named(temporary.path(), None, None, None, Some("Preview")).unwrap();
    assert!(one.bank_path.ends_with("Preview.abank"));
    let all = build_all_projects(temporary.path(), None, None, None).unwrap();
    assert_eq!(all.len(), 2);
    assert!(all.iter().all(|built| built.bank_path.is_file()));
}
