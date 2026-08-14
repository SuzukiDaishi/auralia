//! Cargo-based Auralia project generator.

use crate::{
    error::{AuraliaError, AuraliaResult},
    ids::{AuthoringId, ProjectNamespaceId},
    midi::{MIDI_PPQ, MIDI_SOURCE_SCHEMA, MidiSource},
    toolchain::{BuildResult, build_project},
};
use std::{
    collections::BTreeMap,
    f32::consts::TAU,
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug)]
pub struct CreatedProject {
    pub root: PathBuf,
    pub namespace: ProjectNamespaceId,
    pub demo_bank: BuildResult,
}

pub fn create_project(parent: &Path, project_name: &str) -> AuraliaResult<CreatedProject> {
    validate_name(project_name)?;
    let root = parent.join(project_name);
    if root.exists() && fs::read_dir(&root)?.next().is_some() {
        return Err(AuraliaError::InvalidArgument(format!(
            "project directory is not empty: {}",
            root.display()
        )));
    }
    for directory in [
        "src",
        "audio/content",
        "audio/mixer",
        "audio/controls",
        "audio/banks",
        "media/audio",
        "media/midi",
        "plugins",
        "target",
    ] {
        fs::create_dir_all(root.join(directory))?;
    }

    let namespace = ProjectNamespaceId::new_v7();
    let audio_id = AuthoringId::new_v7();
    let event_id = AuthoringId::new_v7();
    let mixer_id = AuthoringId::new_v7();
    let master_id = AuthoringId::new_v7();
    let parameter_id = AuthoringId::new_v7();
    let midi_id = AuthoringId::new_v7();
    let cargo_name = cargo_package_name(project_name);
    fs::write(
        root.join("Cargo.toml"),
        format!(
            "[package]\nname = {cargo_name:?}\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace]\nmembers = [\"plugins/*\"]\n"
        ),
    )?;
    fs::write(
        root.join("src/lib.rs"),
        "//! Rust extension entry point for this Auralia authoring project.\n",
    )?;
    fs::write(root.join(".gitignore"), "/target/\n/.auralia/session/\n")?;
    fs::write(
        root.join("Auralia.toml"),
        format!(
            "[project]\nname = {project_name:?}\nnamespace = \"{namespace}\"\nlanguage = \"0.4\"\nauthoring_sample_rate = 48000\n\n[sources]\nroots = [\"audio\"]\n\n[media]\nroots = [\"media/audio\", \"media/midi\"]\n\n[build]\ndefault_profile = \"desktop\"\ndefault_bank = \"Main\"\n\n[profile.desktop]\ntarget = \"native\"\n\n[profile.web]\ntarget = \"web\"\n"
        ),
    )?;
    fs::write(
        root.join("audio/content/main.aur"),
        format!(
            "auralia \"0.4\";\nworkunit Content {{ domain Content; mount \"\"; }}\n\n@id(\"{audio_id}\")\naudio DemoTone \"demo.wav\" {{ gain_db -9dB; }}\n\n@id(\"{event_id}\") @display(\"Play demo tone\")\nevent PlayDemo {{ root play DemoTone; }}\n"
        ),
    )?;
    fs::write(
        root.join("audio/mixer/main_mixer.aur"),
        format!(
            "auralia \"0.4\";\nworkunit Mixer {{ domain Mixer; mount \"\"; }}\n\n@id(\"{mixer_id}\")\nmixer MainMixer {{\n  @id(\"{master_id}\") bus Master {{ }}\n}}\n"
        ),
    )?;
    fs::write(
        root.join("audio/controls/controls.aur"),
        format!(
            "auralia \"0.4\";\nworkunit Controls {{ domain Controls; mount \"\"; }}\n\n@id(\"{parameter_id}\")\nparameter DemoIntensity: f32 {{ default 1; min 0; max 1; }}\n"
        ),
    )?;
    fs::write(
        root.join("audio/banks/main_bank.aur"),
        "auralia \"0.4\";\nworkunit Banks { domain Banks; mount \"\"; }\n// Bank Main is linked from all public Event exports in v0.4.x.\n",
    )?;
    fs::write(
        root.join("media/midi/main.aem.json"),
        MidiSource {
            schema: MIDI_SOURCE_SCHEMA.into(),
            ppq: MIDI_PPQ,
            events: Vec::new(),
            extensions: BTreeMap::new(),
        }
        .canonical_json()?,
    )?;
    fs::write(
        root.join("audio/content/midi.aur"),
        format!(
            "auralia \"0.4\";\nworkunit Midi {{ domain Music; mount \"\"; }}\n\n@id(\"{midi_id}\")\nmidi MainSequence \"main.aem.json\";\n"
        ),
    )?;
    write_demo_wave(&root.join("media/audio/demo.wav"))?;
    let demo_bank = build_project(&root, Some("desktop"), None, None)?;
    Ok(CreatedProject {
        root,
        namespace,
        demo_bank,
    })
}

fn validate_name(name: &str) -> AuraliaResult<()> {
    if name.is_empty()
        || !name
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_alphabetic())
        || name
            .chars()
            .any(|ch| !(ch.is_ascii_alphanumeric() || ch == '-' || ch == '_'))
    {
        return Err(AuraliaError::InvalidArgument(
            "project name must begin with an ASCII letter and contain only letters, digits, '-' or '_'"
                .into(),
        ));
    }
    Ok(())
}

fn cargo_package_name(name: &str) -> String {
    let mut out = String::new();
    for (index, ch) in name.chars().enumerate() {
        if ch.is_ascii_uppercase() {
            if index != 0 && !out.ends_with('-') {
                out.push('-');
            }
            out.push(ch.to_ascii_lowercase());
        } else if ch == '_' {
            out.push('-');
        } else {
            out.push(ch.to_ascii_lowercase());
        }
    }
    out
}

fn write_demo_wave(path: &Path) -> AuraliaResult<()> {
    let mut writer = hound::WavWriter::create(
        path,
        hound::WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        },
    )
    .map_err(|error| AuraliaError::InvalidArgument(error.to_string()))?;
    for frame in 0..12_000 {
        let envelope = 1.0 - frame as f32 / 12_000.0;
        let sample = (TAU * 440.0 * frame as f32 / 48_000.0).sin() * envelope * 0.25;
        writer
            .write_sample(sample)
            .map_err(|error| AuraliaError::InvalidArgument(error.to_string()))?;
    }
    writer
        .finalize()
        .map_err(|error| AuraliaError::InvalidArgument(error.to_string()))?;
    Ok(())
}
