use crate::error::{AuraliaError, AuraliaResult};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fmt, str::FromStr};
use uuid::{Uuid, Version};

macro_rules! uuid_id {
    ($name:ident) => {
        #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub Uuid);

        impl $name {
            pub fn new_v7() -> Self {
                Self(Uuid::now_v7())
            }
            pub fn from_bytes(bytes: [u8; 16]) -> Self {
                Self(Uuid::from_bytes(bytes))
            }
            pub fn as_bytes(&self) -> &[u8; 16] {
                self.0.as_bytes()
            }
            pub fn validate_v7(self) -> AuraliaResult<Self> {
                if self.0.get_version() == Some(Version::SortRand) {
                    Ok(self)
                } else {
                    Err(AuraliaError::InvalidUuid(self.0.to_string()))
                }
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({})", stringify!($name), self.0)
            }
        }
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }
        impl FromStr for $name {
            type Err = AuraliaError;
            fn from_str(s: &str) -> Result<Self, Self::Err> {
                Uuid::parse_str(s)
                    .map(Self)
                    .map_err(|_| AuraliaError::InvalidUuid(s.to_owned()))
            }
        }
    };
}

uuid_id!(ProjectNamespaceId);
uuid_id!(AuthoringId);

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ResourceId(pub [u8; 16]);

impl ResourceId {
    pub const ZERO: Self = Self([0; 16]);

    pub fn derive(project: ProjectNamespaceId, object_kind: u16, authoring: AuthoringId) -> Self {
        let mut h = Sha256::new();
        h.update(b"AURALIA_RESOURCE_V1");
        h.update(project.as_bytes());
        h.update(object_kind.to_le_bytes());
        h.update(authoring.as_bytes());
        let digest = h.finalize();
        let mut bytes = [0; 16];
        bytes.copy_from_slice(&digest[..16]);
        Self(bytes)
    }

    pub fn from_hex(value: &str) -> AuraliaResult<Self> {
        let value = value.replace('-', "");
        if value.len() != 32 {
            return Err(AuraliaError::InvalidArgument(
                "ResourceId must contain 32 hex digits".into(),
            ));
        }
        let mut out = [0; 16];
        for (i, chunk) in value.as_bytes().chunks_exact(2).enumerate() {
            let s = std::str::from_utf8(chunk)
                .map_err(|_| AuraliaError::InvalidArgument("invalid ResourceId".into()))?;
            out[i] = u8::from_str_radix(s, 16)
                .map_err(|_| AuraliaError::InvalidArgument("invalid ResourceId hex".into()))?;
        }
        Ok(Self(out))
    }

    pub fn to_hex(self) -> String {
        self.0.iter().map(|b| format!("{b:02x}")).collect()
    }
}

impl fmt::Debug for ResourceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ResourceId({})", self.to_hex())
    }
}
impl fmt::Display for ResourceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}
impl FromStr for ResourceId {
    type Err = AuraliaError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::from_hex(s)
    }
}

macro_rules! typed_index {
    ($name:ident) => {
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
        )]
        #[serde(transparent)]
        pub struct $name(pub u32);
        impl $name {
            pub const INVALID: Self = Self(u32::MAX);
            pub fn is_valid(self) -> bool {
                self != Self::INVALID
            }
            pub fn as_usize(self) -> Option<usize> {
                self.is_valid().then_some(self.0 as usize)
            }
        }
    };
}

typed_index!(ResourceIndex);
typed_index!(NodeIndex);
typed_index!(PropertySetIndex);
typed_index!(BusIndex);
typed_index!(CategoryIndex);
typed_index!(TimelineIndex);
typed_index!(DspGraphIndex);
typed_index!(AttenuationIndex);
typed_index!(BindingIndex);
typed_index!(MediaDescriptorIndex);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RuntimeHandle(pub u64);

impl RuntimeHandle {
    pub const INVALID: Self = Self(0);
    pub fn new(slot: u32, generation: u32) -> AuraliaResult<Self> {
        if generation == 0 {
            return Err(AuraliaError::InvalidArgument(
                "handle generation cannot be zero".into(),
            ));
        }
        let raw = ((generation as u64) << 32) | slot as u64;
        if raw == 0 {
            return Err(AuraliaError::InvalidHandle);
        }
        Ok(Self(raw))
    }
    pub fn slot(self) -> u32 {
        self.0 as u32
    }
    pub fn generation(self) -> u32 {
        (self.0 >> 32) as u32
    }
    pub fn is_valid(self) -> bool {
        self.0 != 0 && self.generation() != 0
    }
}

#[derive(Debug, Clone)]
pub struct HandlePool<T> {
    slots: Vec<HandleSlot<T>>,
    free: Vec<u32>,
}

#[derive(Debug, Clone)]
struct HandleSlot<T> {
    generation: u32,
    value: Option<T>,
}

impl<T> HandlePool<T> {
    pub fn with_capacity(capacity: u32) -> Self {
        let slots = (0..capacity)
            .map(|_| HandleSlot {
                generation: 1,
                value: None,
            })
            .collect();
        let free = (0..capacity).rev().collect();
        Self { slots, free }
    }
    pub fn capacity(&self) -> usize {
        self.slots.len()
    }
    pub fn len(&self) -> usize {
        self.slots.len() - self.free.len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn insert(&mut self, value: T) -> AuraliaResult<RuntimeHandle> {
        let slot = self
            .free
            .pop()
            .ok_or(AuraliaError::ResourceExhausted("handle pool"))?;
        let entry = &mut self.slots[slot as usize];
        entry.value = Some(value);
        RuntimeHandle::new(slot, entry.generation)
    }
    pub fn get(&self, handle: RuntimeHandle) -> AuraliaResult<&T> {
        let entry = self
            .slots
            .get(handle.slot() as usize)
            .ok_or(AuraliaError::InvalidHandle)?;
        if entry.generation != handle.generation() {
            return Err(AuraliaError::InvalidHandle);
        }
        entry.value.as_ref().ok_or(AuraliaError::InvalidHandle)
    }
    pub fn get_mut(&mut self, handle: RuntimeHandle) -> AuraliaResult<&mut T> {
        let entry = self
            .slots
            .get_mut(handle.slot() as usize)
            .ok_or(AuraliaError::InvalidHandle)?;
        if entry.generation != handle.generation() {
            return Err(AuraliaError::InvalidHandle);
        }
        entry.value.as_mut().ok_or(AuraliaError::InvalidHandle)
    }
    pub fn remove(&mut self, handle: RuntimeHandle) -> AuraliaResult<T> {
        let entry = self
            .slots
            .get_mut(handle.slot() as usize)
            .ok_or(AuraliaError::InvalidHandle)?;
        if entry.generation != handle.generation() {
            return Err(AuraliaError::InvalidHandle);
        }
        let value = entry.value.take().ok_or(AuraliaError::InvalidHandle)?;
        entry.generation = entry.generation.wrapping_add(1);
        if entry.generation == 0 {
            entry.generation = 1;
        }
        self.free.push(handle.slot());
        Ok(value)
    }
    pub fn iter_handles(&self) -> impl Iterator<Item = (RuntimeHandle, &T)> {
        self.slots.iter().enumerate().filter_map(|(slot, entry)| {
            entry.value.as_ref().map(|value| {
                (
                    RuntimeHandle(((entry.generation as u64) << 32) | slot as u64),
                    value,
                )
            })
        })
    }
}
