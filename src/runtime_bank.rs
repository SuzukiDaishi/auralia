//! Bank-centric, deployment-only runtime facade.
//!
//! This module deliberately accepts only `.abank` bytes/files. It has no
//! project, source-language, Cargo, media-directory or Editor dependency.

use crate::{
    artifact::load_bank,
    bank::{Bank, core_supported_features},
    error::{AuraliaError, AuraliaResult},
    ids::{ResourceId, RuntimeHandle},
    ir::ControlKind,
    runtime::{Runtime, RuntimeControl},
};
use std::{fs, path::Path, sync::Arc};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BankExportKind {
    Event,
    Parameter,
    State,
    Switch,
    Snapshot,
    Resource,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BankExport {
    pub name: String,
    pub resource_id: ResourceId,
    pub kind: BankExportKind,
}

#[derive(Debug, Clone)]
pub struct RuntimeBank {
    control: RuntimeControl,
    handle: RuntimeHandle,
    exports: Vec<BankExport>,
}

#[derive(Debug, Clone)]
pub struct RuntimeEvent {
    control: RuntimeControl,
    bank: RuntimeHandle,
    resource_id: ResourceId,
}

impl RuntimeControl {
    pub fn open_bank(&self, path: impl AsRef<Path>) -> AuraliaResult<RuntimeBank> {
        self.open_bank_memory(Arc::from(fs::read(path)?))
    }

    pub fn open_bank_memory(&self, bytes: Arc<[u8]>) -> AuraliaResult<RuntimeBank> {
        let bank = Bank::parse(bytes, &core_supported_features())?;
        let artifact = load_bank(&bank)?;
        let exports = bank
            .manifest
            .exports
            .iter()
            .map(|(name, id)| BankExport {
                name: name.clone(),
                resource_id: *id,
                kind: classify(&artifact.program, *id),
            })
            .collect();
        let handle = self.mount_program_with_plugins(
            artifact.logical_bank_id,
            0,
            artifact.program,
            artifact.media,
            artifact.plugin_modules,
        )?;
        Ok(RuntimeBank {
            control: self.clone(),
            handle,
            exports,
        })
    }
}

impl Runtime {
    pub fn open_bank(&self, path: impl AsRef<Path>) -> AuraliaResult<RuntimeBank> {
        self.control().open_bank(path)
    }

    pub fn open_bank_memory(&self, bytes: Arc<[u8]>) -> AuraliaResult<RuntimeBank> {
        self.control().open_bank_memory(bytes)
    }
}

impl RuntimeBank {
    pub fn handle(&self) -> RuntimeHandle {
        self.handle
    }

    pub fn exports(&self) -> &[BankExport] {
        &self.exports
    }

    pub fn find_export(&self, name: &str) -> Option<&BankExport> {
        self.exports.iter().find(|export| export.name == name)
    }

    pub fn event(&self, name: &str) -> AuraliaResult<RuntimeEvent> {
        let export = self.find_export(name).ok_or_else(|| {
            AuraliaError::InvalidArgument(format!("Bank export not found: {name}"))
        })?;
        if export.kind != BankExportKind::Event {
            return Err(AuraliaError::InvalidArgument(format!(
                "Bank export {name} is not an Event"
            )));
        }
        Ok(self.event_id(export.resource_id))
    }

    pub fn event_id(&self, resource_id: ResourceId) -> RuntimeEvent {
        RuntimeEvent {
            control: self.control.clone(),
            bank: self.handle,
            resource_id,
        }
    }

    pub fn play(&self, name: &str) -> AuraliaResult<RuntimeHandle> {
        self.event(name)?.play()
    }

    pub fn play_id(&self, resource_id: ResourceId) -> AuraliaResult<RuntimeHandle> {
        self.event_id(resource_id).play()
    }

    pub fn unload(self) -> AuraliaResult<()> {
        self.control.bank_unload(self.handle)
    }
}

impl RuntimeEvent {
    pub fn resource_id(&self) -> ResourceId {
        self.resource_id
    }

    pub fn play(&self) -> AuraliaResult<RuntimeHandle> {
        self.control.event_play(self.bank, self.resource_id)
    }
}

fn classify(program: &crate::ir::Program, id: ResourceId) -> BankExportKind {
    if program.events.iter().any(|value| value.resource_id == id) {
        BankExportKind::Event
    } else if let Some(control) = program
        .controls
        .iter()
        .find(|value| value.resource_id == id)
    {
        match control.kind {
            ControlKind::Parameter => BankExportKind::Parameter,
            ControlKind::State => BankExportKind::State,
            ControlKind::Switch => BankExportKind::Switch,
        }
    } else if program
        .snapshots
        .iter()
        .any(|value| value.resource_id == id)
    {
        BankExportKind::Snapshot
    } else {
        BankExportKind::Resource
    }
}
