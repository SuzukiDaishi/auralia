use crate::{
    asd1::Value,
    error::{AuraliaError, AuraliaResult},
    ids::{ProjectNamespaceId, ResourceId},
    property::PropertyId,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const LIVE_PROTOCOL_VERSION: u16 = 1;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConnectionState {
    Disconnected,
    Connecting,
    Authenticating,
    Syncing,
    Ready,
    Closing,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum MessageType {
    Hello = 1,
    Challenge = 2,
    Authenticate = 3,
    Capabilities = 4,
    TuningSet = 10,
    TuningRemove = 11,
    TuningClear = 12,
    Solo = 20,
    Mute = 21,
    Bypass = 22,
    Profiler = 30,
    Diagnostic = 31,
    Disconnect = 255,
}
#[derive(Debug, Clone)]
pub struct Frame {
    pub message_type: MessageType,
    pub sequence: u64,
    pub payload: Value,
}
impl Frame {
    pub fn encode(&self) -> AuraliaResult<Vec<u8>> {
        let payload = self.payload.encode()?;
        let len = u32::try_from(12 + payload.len())
            .map_err(|_| AuraliaError::InvalidArgument("live frame too large".into()))?;
        let mut out = Vec::with_capacity(4 + len as usize);
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&LIVE_PROTOCOL_VERSION.to_le_bytes());
        out.extend_from_slice(&(self.message_type as u16).to_le_bytes());
        out.extend_from_slice(&self.sequence.to_le_bytes());
        out.extend_from_slice(&payload);
        Ok(out)
    }
    pub fn decode(bytes: &[u8]) -> AuraliaResult<Self> {
        if bytes.len() < 16 {
            return Err(AuraliaError::InvalidArgument("short live frame".into()));
        }
        let len = u32::from_le_bytes(bytes[..4].try_into().expect("length")) as usize;
        if len + 4 != bytes.len()
            || u16::from_le_bytes(bytes[4..6].try_into().expect("length")) != LIVE_PROTOCOL_VERSION
        {
            return Err(AuraliaError::InvalidArgument(
                "live frame version/length".into(),
            ));
        }
        let raw = u16::from_le_bytes(bytes[6..8].try_into().expect("length"));
        let message_type = match raw {
            1 => MessageType::Hello,
            2 => MessageType::Challenge,
            3 => MessageType::Authenticate,
            4 => MessageType::Capabilities,
            10 => MessageType::TuningSet,
            11 => MessageType::TuningRemove,
            12 => MessageType::TuningClear,
            20 => MessageType::Solo,
            21 => MessageType::Mute,
            22 => MessageType::Bypass,
            30 => MessageType::Profiler,
            31 => MessageType::Diagnostic,
            255 => MessageType::Disconnect,
            _ => return Err(AuraliaError::UnsupportedFeature(raw as u32)),
        };
        Ok(Self {
            message_type,
            sequence: u64::from_le_bytes(bytes[8..16].try_into().expect("length")),
            payload: Value::decode(&bytes[16..])?,
        })
    }
}

#[derive(Debug, Clone)]
pub struct LiveSession {
    pub state: ConnectionState,
    pub namespace: ProjectNamespaceId,
    token: [u8; 16],
    pub tuning: BTreeMap<(ResourceId, PropertyId), f32>,
    pub solo: BTreeMap<ResourceId, bool>,
    pub mute: BTreeMap<ResourceId, bool>,
    pub bypass: BTreeMap<ResourceId, bool>,
}
impl LiveSession {
    pub fn new(namespace: ProjectNamespaceId, token: [u8; 16]) -> AuraliaResult<Self> {
        if token == [0; 16] {
            return Err(AuraliaError::InvalidArgument(
                "live token must be random/nonzero".into(),
            ));
        }
        Ok(Self {
            state: ConnectionState::Disconnected,
            namespace,
            token,
            tuning: BTreeMap::new(),
            solo: BTreeMap::new(),
            mute: BTreeMap::new(),
            bypass: BTreeMap::new(),
        })
    }
    pub fn authenticate(
        &mut self,
        namespace: ProjectNamespaceId,
        proof: [u8; 16],
    ) -> AuraliaResult<()> {
        if namespace != self.namespace || proof != self.token {
            self.state = ConnectionState::Disconnected;
            return Err(AuraliaError::InvalidArgument(
                "live authentication/namespace mismatch".into(),
            ));
        }
        self.state = ConnectionState::Syncing;
        Ok(())
    }
    pub fn ready(&mut self) {
        self.state = ConnectionState::Ready
    }
    pub fn disconnect(&mut self) {
        self.tuning.clear();
        self.solo.clear();
        self.mute.clear();
        self.bypass.clear();
        self.state = ConnectionState::Disconnected
    }
}
