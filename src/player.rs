use crate::{
    artifact::load_bank,
    bank::{Bank, BankFlags, core_supported_features},
    error::{AuraliaError, AuraliaResult},
    ids::{ResourceId, RuntimeHandle},
    ir::{ControlKind, ControlValue, PresentationEntry},
    runtime::{CallbackRecord, CallbackType, EventState, Runtime, RuntimeConfig, RuntimeControl},
    time::TimeTick,
};
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct PlayerMetadata {
    pub title: String,
    pub author: String,
    pub description: String,
    pub artwork: Option<ResourceId>,
    pub duration_hint: Option<TimeTick>,
}

#[derive(Debug, Clone)]
pub struct PlayerParameter {
    pub resource_id: ResourceId,
    pub name: String,
    pub default: ControlValue,
    pub min: Option<f32>,
    pub max: Option<f32>,
    pub presentation: Option<PresentationEntry>,
}

/// Minimal device-independent reference player for a resident SELF_PLAYABLE Bank.
/// A host supplies output buffers and may feed them to any native, WASI or Web backend.
pub struct ReferencePlayer {
    runtime: Runtime,
    control: RuntimeControl,
    bank: RuntimeHandle,
    default_entry: ResourceId,
    selected_entry: ResourceId,
    current: Option<RuntimeHandle>,
    exports: Vec<(String, ResourceId)>,
    parameters: Vec<PlayerParameter>,
    metadata: PlayerMetadata,
    loop_enabled: bool,
    volume: f32,
    callbacks: Vec<CallbackRecord>,
}

impl ReferencePlayer {
    pub fn open_memory(bytes: Arc<[u8]>, config: RuntimeConfig) -> AuraliaResult<Self> {
        let bank_file = Bank::parse(bytes, &core_supported_features())?;
        if !bank_file.flags.contains(BankFlags::STANDALONE)
            || !bank_file.flags.contains(BankFlags::SELF_PLAYABLE)
        {
            return Err(AuraliaError::InvalidBank(
                "reference Player requires STANDALONE + SELF_PLAYABLE".into(),
            ));
        }
        let default_entry = bank_file.manifest.default_entry.ok_or_else(|| {
            AuraliaError::InvalidBank("SELF_PLAYABLE default entry missing".into())
        })?;
        let project_namespace = bank_file.manifest.project_namespace;
        let dependencies = bank_file.manifest.dependencies.clone();
        let manifest_name = bank_file.manifest.name.clone();
        let artifact = load_bank(&bank_file)?;
        let presentation_metadata = artifact.program.presentation_metadata.clone();
        let parameters = artifact
            .program
            .controls
            .iter()
            .filter(|control| control.kind == ControlKind::Parameter)
            .map(|control| PlayerParameter {
                resource_id: control.resource_id,
                name: control.name.clone(),
                default: control.default.clone(),
                min: control.min,
                max: control.max,
                presentation: artifact
                    .program
                    .presentation
                    .iter()
                    .find(|entry| entry.resource_id == control.resource_id)
                    .cloned(),
            })
            .collect();
        let metadata = PlayerMetadata {
            title: if presentation_metadata.title.is_empty() {
                manifest_name
            } else {
                presentation_metadata.title
            },
            author: presentation_metadata.author,
            description: presentation_metadata.description,
            artwork: presentation_metadata.artwork,
            duration_hint: presentation_metadata.duration_hint,
        };
        let exports = bank_file.manifest.exports.clone();
        let runtime = Runtime::new(config)?;
        let control = runtime.control();
        let bank = control.mount_program_with_metadata_and_plugins(
            artifact.logical_bank_id,
            project_namespace,
            dependencies,
            0,
            artifact.program,
            artifact.media,
            artifact.plugin_modules,
        )?;
        let current = Some(control.event_create(bank, default_entry)?);
        Ok(Self {
            runtime,
            control,
            bank,
            default_entry,
            selected_entry: default_entry,
            current,
            exports,
            parameters,
            metadata,
            loop_enabled: false,
            volume: 1.0,
            callbacks: Vec::new(),
        })
    }

    pub fn metadata(&self) -> &PlayerMetadata {
        &self.metadata
    }

    pub fn exports(&self) -> &[(String, ResourceId)] {
        &self.exports
    }

    pub fn parameters(&self) -> &[PlayerParameter] {
        &self.parameters
    }

    pub fn selected_entry(&self) -> ResourceId {
        self.selected_entry
    }

    pub fn select_default(&mut self) -> AuraliaResult<()> {
        self.select_entry(self.default_entry)
    }

    pub fn select_export(&mut self, name: &str) -> AuraliaResult<()> {
        let entry = self
            .exports
            .iter()
            .find(|(candidate, _)| candidate == name)
            .map(|(_, resource)| *resource)
            .ok_or_else(|| AuraliaError::InvalidArgument(format!("export not found: {name}")))?;
        self.select_entry(entry)
    }

    pub fn play(&mut self) -> AuraliaResult<()> {
        let handle = match self.current {
            Some(handle) => match self.control.event_get_state(handle) {
                Ok(EventState::Prepared) => handle,
                Ok(EventState::Paused) => {
                    return self.control.event_pause(handle, false);
                }
                Ok(EventState::Scheduled | EventState::Active | EventState::Releasing) => {
                    return Ok(());
                }
                Ok(EventState::Finished | EventState::FinishedBeforeAudible) | Err(_) => {
                    let handle = self.control.event_create(self.bank, self.selected_entry)?;
                    self.current = Some(handle);
                    handle
                }
            },
            None => {
                let handle = self.control.event_create(self.bank, self.selected_entry)?;
                self.current = Some(handle);
                handle
            }
        };
        self.control.event_start(handle)
    }

    pub fn pause(&self, paused: bool) -> AuraliaResult<()> {
        let handle = self
            .current
            .ok_or_else(|| AuraliaError::InvalidArgument("nothing is selected".into()))?;
        self.control.event_pause(handle, paused)
    }

    pub fn stop(&mut self) -> AuraliaResult<()> {
        if let Some(handle) = self.current.take() {
            self.control.event_stop(handle, TimeTick(0))?;
        }
        Ok(())
    }

    pub fn seek(&self, position: TimeTick) -> AuraliaResult<()> {
        let handle = self
            .current
            .ok_or_else(|| AuraliaError::InvalidArgument("nothing is selected".into()))?;
        self.control.event_seek(handle, position)
    }

    pub fn position(&self) -> AuraliaResult<TimeTick> {
        let handle = self
            .current
            .ok_or_else(|| AuraliaError::InvalidArgument("nothing is selected".into()))?;
        self.control.event_get_position(handle)
    }

    pub fn duration_hint(&self) -> AuraliaResult<Option<TimeTick>> {
        if self.metadata.duration_hint.is_some() {
            return Ok(self.metadata.duration_hint);
        }
        let Some(handle) = self.current else {
            return Ok(None);
        };
        self.control.event_get_duration_hint(handle)
    }

    pub fn set_loop_enabled(&mut self, enabled: bool) {
        self.loop_enabled = enabled;
    }

    pub fn loop_enabled(&self) -> bool {
        self.loop_enabled
    }

    pub fn set_volume(&mut self, volume: f32) -> AuraliaResult<()> {
        if !volume.is_finite() || volume < 0.0 {
            return Err(AuraliaError::InvalidArgument(
                "Player volume must be finite and non-negative".into(),
            ));
        }
        self.volume = volume;
        Ok(())
    }

    pub fn set_parameter_f32(&self, parameter: ResourceId, value: f32) -> AuraliaResult<()> {
        let handle = self
            .current
            .ok_or_else(|| AuraliaError::InvalidArgument("nothing is selected".into()))?;
        self.control.event_set_parameter(handle, parameter, value)
    }

    pub fn render(&mut self, frames: u32, interleaved: &mut [f32]) -> AuraliaResult<()> {
        self.runtime.render(frames, interleaved)?;
        if self.volume != 1.0 {
            for sample in interleaved {
                *sample *= self.volume;
            }
        }
        let current = self.current;
        let mut finished = false;
        self.control.dispatch_callbacks(|record| {
            if record.callback_type == CallbackType::EventFinished
                && current.is_some_and(|handle| handle == record.handle)
            {
                finished = true;
            }
            self.callbacks.push(record);
        });
        if finished {
            self.current = None;
            if self.loop_enabled {
                self.play()?;
            }
        }
        Ok(())
    }

    pub fn drain_callbacks(&mut self) -> impl Iterator<Item = CallbackRecord> + '_ {
        self.callbacks.drain(..)
    }

    fn select_entry(&mut self, entry: ResourceId) -> AuraliaResult<()> {
        self.stop()?;
        self.selected_entry = entry;
        self.current = Some(self.control.event_create(self.bank, entry)?);
        Ok(())
    }
}
