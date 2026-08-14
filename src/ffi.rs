//! Stable C ABI v1. All owned objects are opaque and all errors are returned as codes.

use crate::{
    AuraliaError, RUNTIME_ABI_VERSION,
    artifact::{LoadedBankMetadata, load_bank},
    bank::{Bank, core_supported_features},
    error::{DiagnosticClass, Severity},
    ids::{HandlePool, ResourceId, RuntimeHandle},
    io::{
        BankLoadingProgress, IoAlignment, IoBankMountDriver, IoBankMountStatus, IoCompletionResult,
        IoScheduler, IssuedBankRead,
    },
    runtime::{
        CallbackRecord, CallbackType, ExternalEventTimeDomain, OutputLayout, PcmMedia, Runtime,
        RuntimeConfig, RuntimeControl, SpatialTransform, VoiceDecisionKind,
    },
    time::TimeTick,
    wasm::WasmEvent,
};
use std::{
    cell::UnsafeCell,
    collections::BTreeMap,
    ffi::{CString, c_char, c_void},
    panic::{AssertUnwindSafe, catch_unwind},
    ptr, slice,
    sync::{Arc, Condvar, Mutex},
};

pub const AURALIA_OK: i32 = 0;
pub const AURALIA_INVALID_ARGUMENT: i32 = 1;
pub const AURALIA_INVALID_HANDLE: i32 = 2;
pub const AURALIA_QUEUE_FULL: i32 = 3;
pub const AURALIA_RESOURCE_EXHAUSTED: i32 = 4;
pub const AURALIA_UNSUPPORTED_FEATURE: i32 = 5;
pub const AURALIA_INVALID_BANK: i32 = 6;
pub const AURALIA_CANCELED: i32 = 7;
pub const AURALIA_IO_ERROR: i32 = 8;
pub const AURALIA_INTERNAL_ERROR: i32 = 255;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct AuraliaRuntimeConfig {
    pub struct_size: u32,
    pub abi_version: u32,
    pub sample_rate: u32,
    pub max_block_frames: u32,
    pub output_layout: u32,
    pub max_bank_handles: u32,
    pub max_scope_handles: u32,
    pub max_event_instances: u32,
    pub max_logical_voices: u32,
    pub max_physical_voices: u32,
    pub max_snapshot_instances: u32,
    pub max_actions_per_block: u32,
    pub command_queue_capacity: u32,
    pub callback_queue_capacity: u32,
    pub critical_callback_capacity: u32,
    pub diagnostic_queue_capacity: u32,
    pub profiler_queue_capacity: u32,
    pub max_io_requests: u32,
    pub random_seed: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct AuraliaCallbackRecord {
    pub struct_size: u32,
    pub callback_type: u32,
    pub runtime_sample_time: u64,
    pub handle: u64,
    pub resource_id: [u8; 16],
    pub marker_or_user_id: u32,
    pub flags: u32,
    pub user_data: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct AuraliaDiagnosticRecord {
    pub struct_size: u32,
    pub severity: u32,
    pub code: u32,
    pub classification: u32,
    pub runtime_sample_time: u64,
    pub handle: u64,
    pub resource_id: [u8; 16],
    pub message_template_id: u32,
    pub reserved: u32,
    pub numeric_context: [i64; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct AuraliaVoiceDecisionRecord {
    pub struct_size: u32,
    pub kind: u32,
    pub reason: u32,
    pub reserved: u32,
    pub runtime_sample_time: u64,
    pub victim_resource_id: [u8; 16],
    pub winner_resource_id: [u8; 16],
    pub victim_handle: u64,
    pub winner_handle: u64,
    pub victim_priority: u32,
    pub winner_priority: u32,
    pub victim_audibility_q8: i32,
    pub winner_audibility_q8: i32,
    pub victim_start: u64,
    pub winner_start: u64,
    pub victim_serial: u64,
    pub winner_serial: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct AuraliaAudioBytesDescriptor {
    pub struct_size: u32,
    pub sample_rate: u32,
    pub channels: u32,
    pub sample_format: u32,
    pub frames: u64,
    pub user_data: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct AuraliaAudioStreamDescriptor {
    pub struct_size: u32,
    pub sample_rate: u32,
    pub channels: u32,
    pub capacity_frames: u32,
    pub user_data: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct AuraliaEventStreamDescriptor {
    pub struct_size: u32,
    pub capacity_events: u32,
    pub user_data: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct AuraliaBankLoadingProgress {
    pub struct_size: u32,
    pub stage: u32,
    pub bytes_loaded: u64,
    pub bytes_total: u64,
    pub resources_ready: u32,
    pub resources_total: u32,
    pub flags: u32,
    pub reserved: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct AuraliaEventRecordV1 {
    pub event_type: u16,
    pub flags: u16,
    pub sample_offset: u32,
    pub note_or_target_id: u64,
    pub value0: f32,
    pub value1: f32,
    pub id: u32,
    pub reserved: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct AuraliaSpatialTransform {
    pub struct_size: u32,
    pub position: [f32; 3],
    pub orientation_xyzw: [f32; 4],
}

pub type AuraliaIoFile = u64;
pub type AuraliaIoRequest = u64;
pub type AuraliaIoOpen =
    Option<unsafe extern "C" fn(*mut c_void, *const c_char, *mut AuraliaIoFile) -> i32>;
pub type AuraliaIoReadAsync = Option<
    unsafe extern "C" fn(
        *mut c_void,
        AuraliaIoFile,
        u64,
        u32,
        *mut c_void,
        AuraliaIoRequest,
    ) -> i32,
>;
pub type AuraliaIoCancel = Option<unsafe extern "C" fn(*mut c_void, AuraliaIoRequest) -> i32>;
pub type AuraliaIoClose = Option<unsafe extern "C" fn(*mut c_void, AuraliaIoFile)>;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct AuraliaIoProviderV1 {
    pub struct_size: u32,
    pub offset_alignment: u32,
    pub size_alignment: u32,
    pub destination_alignment: u32,
    pub user: *mut c_void,
    pub open: AuraliaIoOpen,
    pub read_async: AuraliaIoReadAsync,
    pub cancel: AuraliaIoCancel,
    pub close: AuraliaIoClose,
}

struct IoFfiState {
    provider: Option<AuraliaIoProviderV1>,
    scheduler: IoScheduler,
    request_mounts: BTreeMap<u64, RuntimeHandle>,
    mounts: HandlePool<IoFfiMount>,
    max_requests: u32,
    shutting_down: bool,
}

struct IoFfiMount {
    file: AuraliaIoFile,
    mount_priority: i32,
    driver: IoBankMountDriver,
    published_bank: Option<RuntimeHandle>,
    publishing: bool,
    publish_error: Option<i32>,
    file_closed: bool,
    retiring: bool,
}

unsafe impl Send for IoFfiState {}

pub type AuraliaCallback = Option<unsafe extern "C" fn(*const AuraliaCallbackRecord, *mut c_void)>;

struct MountedBank {
    default_entry: Option<ResourceId>,
    exports: Vec<(String, ResourceId)>,
    io_mount: Option<RuntimeHandle>,
}

pub struct AuraliaRuntime {
    runtime: UnsafeCell<Runtime>,
    control: RuntimeControl,
    banks: Mutex<BTreeMap<u64, MountedBank>>,
    callback: Mutex<(AuraliaCallback, usize)>,
    io: Mutex<IoFfiState>,
    io_idle: Condvar,
}
// Control methods touch only lock-free queues/control mutexes; the host contract permits exactly one render caller.
unsafe impl Send for AuraliaRuntime {}
unsafe impl Sync for AuraliaRuntime {}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_runtime_config_init(config: *mut AuraliaRuntimeConfig) -> i32 {
    ffi(|| {
        let config = unsafe { config.as_mut() }
            .ok_or(AuraliaError::InvalidArgument("config is null".into()))?;
        *config = config_from_runtime(&RuntimeConfig::default());
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_runtime_create(
    config: *const AuraliaRuntimeConfig,
    output: *mut *mut AuraliaRuntime,
) -> i32 {
    ffi(|| {
        let source = unsafe { config.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("config is null".into()))?;
        if source.struct_size < size_of::<AuraliaRuntimeConfig>() as u32
            || source.abi_version != RUNTIME_ABI_VERSION
        {
            return Err(AuraliaError::InvalidArgument(
                "config size/ABI mismatch".into(),
            ));
        }
        if output.is_null() {
            return Err(AuraliaError::InvalidArgument("output is null".into()));
        }
        let runtime_config = runtime_from_config(source)?;
        let runtime = Runtime::new(runtime_config.clone())?;
        let control = runtime.control();
        let boxed = Box::new(AuraliaRuntime {
            runtime: UnsafeCell::new(runtime),
            control,
            banks: Mutex::new(BTreeMap::new()),
            callback: Mutex::new((None, 0)),
            io: Mutex::new(IoFfiState {
                provider: None,
                scheduler: IoScheduler::new(
                    runtime_config.max_io_requests,
                    IoAlignment {
                        offset: 1,
                        size: 1,
                        destination: 1,
                    },
                )?,
                request_mounts: BTreeMap::new(),
                mounts: HandlePool::with_capacity(runtime_config.max_bank_handles),
                max_requests: runtime_config.max_io_requests,
                shutting_down: false,
            }),
            io_idle: Condvar::new(),
        });
        unsafe { *output = Box::into_raw(boxed) };
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_runtime_destroy(runtime: *mut AuraliaRuntime) {
    if !runtime.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            let runtime = unsafe { Box::from_raw(runtime) };
            let (provider, requests) = {
                let mut state = runtime.io.lock().unwrap_or_else(|error| error.into_inner());
                state.shutting_down = true;
                let provider = state.provider;
                let mount_handles = state
                    .mounts
                    .iter_handles()
                    .map(|(handle, _)| handle)
                    .collect::<Vec<_>>();
                let mut requests = Vec::new();
                for mount_handle in mount_handles {
                    let IoFfiState {
                        scheduler, mounts, ..
                    } = &mut *state;
                    if let Ok(mount) = mounts.get_mut(mount_handle) {
                        if let Ok(mut canceled) = mount.driver.cancel(scheduler) {
                            requests.append(&mut canceled);
                        }
                    }
                }
                (provider, requests)
            };
            if let Some(provider) = provider {
                for request in requests {
                    let _ = unsafe {
                        provider.cancel.expect("validated provider")(provider.user, request.0)
                    };
                }
                let mut state = runtime.io.lock().unwrap_or_else(|error| error.into_inner());
                while state.scheduler.outstanding() != 0 {
                    state = runtime
                        .io_idle
                        .wait(state)
                        .unwrap_or_else(|error| error.into_inner());
                }
                let mount_handles = state
                    .mounts
                    .iter_handles()
                    .map(|(handle, _)| handle)
                    .collect::<Vec<_>>();
                let files = mount_handles
                    .into_iter()
                    .filter_map(|handle| {
                        let mount = state.mounts.get_mut(handle).ok()?;
                        if mount.file_closed {
                            None
                        } else {
                            mount.file_closed = true;
                            Some(mount.file)
                        }
                    })
                    .collect::<Vec<_>>();
                drop(state);
                for file in files {
                    unsafe { provider.close.expect("validated provider")(provider.user, file) };
                }
            }
            drop(runtime);
        }));
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_runtime_render(
    runtime: *mut AuraliaRuntime,
    frames: u32,
    interleaved: *mut f32,
    sample_count: usize,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        if interleaved.is_null() {
            return Err(AuraliaError::InvalidArgument("output is null".into()));
        }
        let output = unsafe { slice::from_raw_parts_mut(interleaved, sample_count) };
        unsafe { (&mut *runtime.runtime.get()).render(frames, output) }
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_bank_load_memory(
    runtime: *mut AuraliaRuntime,
    bytes: *const u8,
    length: usize,
    mount_priority: i32,
    output: *mut u64,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        if bytes.is_null() || output.is_null() {
            return Err(AuraliaError::InvalidArgument(
                "bank input/output is null".into(),
            ));
        }
        let owned: Arc<[u8]> = Arc::from(unsafe { slice::from_raw_parts(bytes, length) }.to_vec());
        let bank = Bank::parse(owned, &core_supported_features())?;
        let artifact = load_bank(&bank)?;
        let handle = runtime.control.mount_program_with_metadata_and_plugins(
            artifact.logical_bank_id,
            bank.manifest.project_namespace,
            bank.manifest.dependencies.clone(),
            mount_priority,
            artifact.program,
            artifact.media,
            artifact.plugin_modules,
        )?;
        runtime
            .banks
            .lock()
            .map_err(|_| AuraliaError::Internal("FFI bank mutex poisoned".into()))?
            .insert(
                handle.0,
                MountedBank {
                    default_entry: bank.manifest.default_entry,
                    exports: bank.manifest.exports,
                    io_mount: None,
                },
            );
        unsafe { *output = handle.0 };
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_bank_unload(runtime: *mut AuraliaRuntime, bank: u64) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        let handle = RuntimeHandle(bank);
        let mut banks = runtime
            .banks
            .lock()
            .map_err(|_| AuraliaError::Internal("FFI bank mutex poisoned".into()))?;
        let io_mount = banks
            .get(&handle.0)
            .ok_or(AuraliaError::InvalidHandle)?
            .io_mount;
        // The bank lock prevents a concurrent media prepare from starting while
        // retirement and I/O cancellation are committed.
        runtime.control.bank_unload(handle)?;
        let mut cancel = None;
        let mut close = None;
        if let Some(io_mount) = io_mount {
            let mut state = runtime
                .io
                .lock()
                .map_err(|_| AuraliaError::Internal("FFI I/O mutex poisoned".into()))?;
            let provider = state
                .provider
                .ok_or_else(|| AuraliaError::InvalidArgument("I/O provider is not set".into()))?;
            let requests = {
                let IoFfiState {
                    scheduler, mounts, ..
                } = &mut *state;
                let mount = mounts.get_mut(io_mount)?;
                let requests = mount.driver.cancel(scheduler)?;
                mount.retiring = true;
                mount.published_bank = None;
                requests
            };
            if requests.is_empty() {
                let mut mount = state.mounts.remove(io_mount)?;
                if !mount.file_closed {
                    mount.file_closed = true;
                    close = Some((provider, mount.file));
                }
            } else {
                cancel = Some((provider, requests));
            }
        }
        banks.remove(&handle.0).ok_or(AuraliaError::InvalidHandle)?;
        drop(banks);
        if let Some((provider, requests)) = cancel {
            for request in requests {
                let _ = unsafe {
                    provider.cancel.expect("validated provider")(provider.user, request.0)
                };
            }
        }
        if let Some((provider, file)) = close {
            unsafe { provider.close.expect("validated provider")(provider.user, file) };
        }
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_bank_export_count(
    runtime: *mut AuraliaRuntime,
    bank: u64,
    output: *mut u32,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        if output.is_null() {
            return Err(AuraliaError::InvalidArgument("output is null".into()));
        }
        let count = runtime
            .banks
            .lock()
            .map_err(|_| AuraliaError::Internal("FFI bank mutex poisoned".into()))?
            .get(&bank)
            .ok_or(AuraliaError::InvalidHandle)?
            .exports
            .len();
        unsafe {
            *output =
                u32::try_from(count).map_err(|_| AuraliaError::ResourceExhausted("export count"))?
        };
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_bank_export_at(
    runtime: *mut AuraliaRuntime,
    bank: u64,
    index: u32,
    name_buffer: *mut u8,
    name_capacity: usize,
    output_name_len: *mut usize,
    output_id: *mut u8,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        if output_name_len.is_null() || output_id.is_null() {
            return Err(AuraliaError::InvalidArgument(
                "export output is null".into(),
            ));
        }
        let banks = runtime
            .banks
            .lock()
            .map_err(|_| AuraliaError::Internal("FFI bank mutex poisoned".into()))?;
        let (name, resource_id) = banks
            .get(&bank)
            .ok_or(AuraliaError::InvalidHandle)?
            .exports
            .get(index as usize)
            .ok_or_else(|| AuraliaError::InvalidArgument("export index is out of range".into()))?;
        unsafe { *output_name_len = name.len() };
        if name_capacity != 0 {
            if name_buffer.is_null() || name_capacity < name.len() {
                return Err(AuraliaError::InvalidArgument(
                    "export name buffer is too small".into(),
                ));
            }
            unsafe {
                ptr::copy_nonoverlapping(name.as_ptr(), name_buffer, name.len());
            }
        }
        unsafe { ptr::copy_nonoverlapping(resource_id.0.as_ptr(), output_id, 16) };
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_bank_find_export(
    runtime: *mut AuraliaRuntime,
    bank: u64,
    name: *const u8,
    name_len: usize,
    output_id: *mut u8,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        if name.is_null() || output_id.is_null() {
            return Err(AuraliaError::InvalidArgument("name/output is null".into()));
        }
        let name = std::str::from_utf8(unsafe { slice::from_raw_parts(name, name_len) })
            .map_err(|_| AuraliaError::InvalidArgument("export name is not UTF-8".into()))?;
        let banks = runtime
            .banks
            .lock()
            .map_err(|_| AuraliaError::Internal("FFI bank mutex poisoned".into()))?;
        let id = banks
            .get(&bank)
            .ok_or(AuraliaError::InvalidHandle)?
            .exports
            .iter()
            .find(|(candidate, _)| candidate == name)
            .map(|(_, id)| *id)
            .ok_or_else(|| AuraliaError::InvalidArgument("export not found".into()))?;
        unsafe { ptr::copy_nonoverlapping(id.0.as_ptr(), output_id, 16) };
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_event_create(
    runtime: *mut AuraliaRuntime,
    bank: u64,
    resource_id: *const u8,
    output: *mut u64,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        if resource_id.is_null() || output.is_null() {
            return Err(AuraliaError::InvalidArgument(
                "event input/output is null".into(),
            ));
        }
        let id = ResourceId(
            unsafe { slice::from_raw_parts(resource_id, 16) }
                .try_into()
                .expect("length"),
        );
        let event = runtime.control.event_create(RuntimeHandle(bank), id)?;
        unsafe { *output = event.0 };
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_event_create_in_scope(
    runtime: *mut AuraliaRuntime,
    bank: u64,
    resource_id: *const u8,
    scope: u64,
    output: *mut u64,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        if output.is_null() {
            return Err(AuraliaError::InvalidArgument("output is null".into()));
        }
        let id = unsafe { read_resource_id(resource_id) }?;
        let handle = runtime.control.event_create_in_scope(
            RuntimeHandle(bank),
            id,
            (scope != 0).then_some(RuntimeHandle(scope)),
        )?;
        unsafe { *output = handle.0 };
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_event_play_default(
    runtime: *mut AuraliaRuntime,
    bank: u64,
    output: *mut u64,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        if output.is_null() {
            return Err(AuraliaError::InvalidArgument("output is null".into()));
        }
        let bank_handle = RuntimeHandle(bank);
        let event = runtime
            .banks
            .lock()
            .map_err(|_| AuraliaError::Internal("FFI bank mutex poisoned".into()))?
            .get(&bank_handle.0)
            .ok_or(AuraliaError::InvalidHandle)?
            .default_entry
            .ok_or_else(|| AuraliaError::InvalidArgument("bank has no default event".into()))?;
        let handle = runtime.control.event_play(bank_handle, event)?;
        unsafe { *output = handle.0 };
        Ok(())
    })
}

macro_rules! event_call {
    ($name:ident, $method:ident) => {
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name(runtime: *mut AuraliaRuntime, event: u64) -> i32 {
            ffi(|| {
                let runtime = unsafe { runtime.as_ref() }
                    .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
                runtime.control.$method(RuntimeHandle(event))
            })
        }
    };
}
event_call!(auralia_event_start, event_start);

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_event_start_at(
    runtime: *mut AuraliaRuntime,
    event: u64,
    runtime_sample_time: u64,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        runtime
            .control
            .event_start_at(RuntimeHandle(event), runtime_sample_time)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_event_play(
    runtime: *mut AuraliaRuntime,
    bank: u64,
    resource_id: *const u8,
    output: *mut u64,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        if output.is_null() {
            return Err(AuraliaError::InvalidArgument("output is null".into()));
        }
        let handle = runtime.control.event_play(RuntimeHandle(bank), unsafe {
            read_resource_id(resource_id)
        }?)?;
        unsafe { *output = handle.0 };
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_event_play_resolved(
    runtime: *mut AuraliaRuntime,
    logical_bank_id: *const u8,
    resource_id: *const u8,
    output: *mut u64,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        if output.is_null() {
            return Err(AuraliaError::InvalidArgument("output is null".into()));
        }
        let handle = runtime
            .control
            .event_play_resolved(unsafe { read_resource_id(logical_bank_id) }?, unsafe {
                read_resource_id(resource_id)
            }?)?;
        unsafe { *output = handle.0 };
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_event_set_parameter_f32(
    runtime: *mut AuraliaRuntime,
    event: u64,
    parameter_id: *const u8,
    value: f32,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        runtime.control.event_set_parameter(
            RuntimeHandle(event),
            unsafe { read_resource_id(parameter_id) }?,
            value,
        )
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_event_set_parameter_f32_at(
    runtime: *mut AuraliaRuntime,
    event: u64,
    parameter_id: *const u8,
    value: f32,
    runtime_sample_time: u64,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        runtime.control.event_set_parameter_at(
            RuntimeHandle(event),
            unsafe { read_resource_id(parameter_id) }?,
            value,
            runtime_sample_time,
        )
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_parameter_ramp_f32(
    runtime: *mut AuraliaRuntime,
    event: u64,
    parameter_id: *const u8,
    target: f32,
    duration_ticks: u64,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        runtime.control.event_ramp_parameter(
            RuntimeHandle(event),
            unsafe { read_resource_id(parameter_id) }?,
            target,
            TimeTick(duration_ticks),
        )
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_event_set_switch(
    runtime: *mut AuraliaRuntime,
    event: u64,
    switch_id: *const u8,
    value: u32,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        runtime.control.event_set_switch(
            RuntimeHandle(event),
            unsafe { read_resource_id(switch_id) }?,
            value,
        )
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_event_set_state(
    runtime: *mut AuraliaRuntime,
    event: u64,
    state_id: *const u8,
    value: u32,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        runtime.control.event_set_state(
            RuntimeHandle(event),
            unsafe { read_resource_id(state_id) }?,
            value,
        )
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_scope_create(
    runtime: *mut AuraliaRuntime,
    parent: u64,
    output: *mut u64,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        if output.is_null() {
            return Err(AuraliaError::InvalidArgument("output is null".into()));
        }
        let handle = runtime
            .control
            .scope_create((parent != 0).then_some(RuntimeHandle(parent)))?;
        unsafe { *output = handle.0 };
        Ok(())
    })
}

event_call!(auralia_scope_destroy, scope_destroy);

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_scope_set_parameter_f32(
    runtime: *mut AuraliaRuntime,
    scope: u64,
    parameter_id: *const u8,
    value: f32,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        runtime.control.scope_set_parameter(
            RuntimeHandle(scope),
            unsafe { read_resource_id(parameter_id) }?,
            value,
        )
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_scope_set_parameter_f32_at(
    runtime: *mut AuraliaRuntime,
    scope: u64,
    parameter_id: *const u8,
    value: f32,
    runtime_sample_time: u64,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        runtime.control.scope_set_parameter_at(
            RuntimeHandle(scope),
            unsafe { read_resource_id(parameter_id) }?,
            value,
            runtime_sample_time,
        )
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_scope_set_switch(
    runtime: *mut AuraliaRuntime,
    scope: u64,
    switch_id: *const u8,
    value: u32,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        runtime.control.scope_set_switch(
            RuntimeHandle(scope),
            unsafe { read_resource_id(switch_id) }?,
            value,
        )
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_runtime_set_locale(
    runtime: *mut AuraliaRuntime,
    locale: *const u8,
    locale_len: usize,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        if locale.is_null() {
            return Err(AuraliaError::InvalidArgument("locale is null".into()));
        }
        let locale = std::str::from_utf8(unsafe { slice::from_raw_parts(locale, locale_len) })
            .map_err(|_| AuraliaError::InvalidArgument("locale is not UTF-8".into()))?;
        runtime.control.set_locale(locale)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_runtime_set_io_provider(
    runtime: *mut AuraliaRuntime,
    provider: *const AuraliaIoProviderV1,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        let mut state = runtime
            .io
            .lock()
            .map_err(|_| AuraliaError::Internal("FFI I/O mutex poisoned".into()))?;
        if state.scheduler.outstanding() != 0 || !state.mounts.is_empty() {
            return Err(AuraliaError::InvalidArgument(
                "cannot replace I/O provider while I/O mounts exist".into(),
            ));
        }
        if provider.is_null() {
            state.provider = None;
            state.scheduler = IoScheduler::new(
                state.max_requests,
                IoAlignment {
                    offset: 1,
                    size: 1,
                    destination: 1,
                },
            )?;
            state.request_mounts.clear();
            return Ok(());
        }
        let provider = *unsafe { provider.as_ref() }.expect("checked");
        if provider.struct_size < size_of::<AuraliaIoProviderV1>() as u32
            || provider.open.is_none()
            || provider.read_async.is_none()
            || provider.cancel.is_none()
            || provider.close.is_none()
        {
            return Err(AuraliaError::InvalidArgument(
                "I/O provider v1 is incomplete".into(),
            ));
        }
        let alignment = IoAlignment {
            offset: provider.offset_alignment,
            size: provider.size_alignment,
            destination: provider.destination_alignment,
        }
        .normalized()?;
        state.scheduler = IoScheduler::new(state.max_requests, alignment)?;
        state.provider = Some(provider);
        state.request_mounts.clear();
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_runtime_set_listener_transform(
    runtime: *mut AuraliaRuntime,
    transform: *const AuraliaSpatialTransform,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        let transform = unsafe { transform.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("transform is null".into()))?;
        if transform.struct_size < size_of::<AuraliaSpatialTransform>() as u32 {
            return Err(AuraliaError::InvalidArgument(
                "spatial transform size mismatch".into(),
            ));
        }
        runtime.control.set_listener_spatial(SpatialTransform {
            position: transform.position,
            orientation: transform.orientation_xyzw,
        })
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_event_set_spatial_transform(
    runtime: *mut AuraliaRuntime,
    event: u64,
    transform: *const AuraliaSpatialTransform,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        let transform = unsafe { transform.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("transform is null".into()))?;
        if transform.struct_size < size_of::<AuraliaSpatialTransform>() as u32 {
            return Err(AuraliaError::InvalidArgument(
                "spatial transform size mismatch".into(),
            ));
        }
        runtime.control.event_set_spatial(
            RuntimeHandle(event),
            SpatialTransform {
                position: transform.position,
                orientation: transform.orientation_xyzw,
            },
        )
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_bank_mount_io(
    runtime: *mut AuraliaRuntime,
    locator: *const u8,
    locator_len: usize,
    mount_priority: i32,
    output_mount: *mut u64,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        if locator.is_null() || output_mount.is_null() {
            return Err(AuraliaError::InvalidArgument(
                "I/O Bank locator/output is null".into(),
            ));
        }
        let locator = CString::new(unsafe { slice::from_raw_parts(locator, locator_len) })
            .map_err(|_| AuraliaError::InvalidArgument("Bank locator contains NUL".into()))?;
        let provider = runtime
            .io
            .lock()
            .map_err(|_| AuraliaError::Internal("FFI I/O mutex poisoned".into()))?
            .provider
            .ok_or_else(|| AuraliaError::InvalidArgument("I/O provider is not set".into()))?;
        let mut file = 0;
        let open_result = unsafe {
            provider.open.expect("validated provider")(provider.user, locator.as_ptr(), &mut file)
        };
        if open_result != AURALIA_OK {
            return Err(AuraliaError::IoProvider);
        }

        let (mount_handle, issued) = {
            let mut state = runtime
                .io
                .lock()
                .map_err(|_| AuraliaError::Internal("FFI I/O mutex poisoned".into()))?;
            let mount_handle = match state.mounts.insert(IoFfiMount {
                file,
                mount_priority,
                driver: IoBankMountDriver::new(None),
                published_bank: None,
                publishing: false,
                publish_error: None,
                file_closed: false,
                retiring: false,
            }) {
                Ok(handle) => handle,
                Err(error) => {
                    unsafe { provider.close.expect("validated provider")(provider.user, file) };
                    return Err(error);
                }
            };
            let issued = {
                let IoFfiState {
                    scheduler, mounts, ..
                } = &mut *state;
                mounts.get_mut(mount_handle)?.driver.pump(scheduler)?
            };
            for read in &issued {
                state
                    .request_mounts
                    .insert(read.physical.request.0, mount_handle);
            }
            (mount_handle, issued)
        };
        unsafe { *output_mount = mount_handle.0 };
        dispatch_io_reads(runtime, mount_handle, provider, file, issued)?;
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_bank_mount_poll(
    runtime: *mut AuraliaRuntime,
    mount: u64,
    output_complete: *mut bool,
    output_bank: *mut u64,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        if output_complete.is_null() || output_bank.is_null() {
            return Err(AuraliaError::InvalidArgument("poll output is null".into()));
        }
        let state = runtime
            .io
            .lock()
            .map_err(|_| AuraliaError::Internal("FFI I/O mutex poisoned".into()))?;
        let mount = state.mounts.get(RuntimeHandle(mount))?;
        if let Some(code) = mount.publish_error {
            return Err(error_from_result_code(code));
        }
        match mount.driver.status() {
            IoBankMountStatus::Canceled => return Err(AuraliaError::Canceled),
            IoBankMountStatus::IoError => return Err(AuraliaError::IoProvider),
            IoBankMountStatus::Loading | IoBankMountStatus::Ready => {}
        }
        unsafe {
            *output_complete = mount.published_bank.is_some();
            *output_bank = mount.published_bank.map_or(0, |handle| handle.0);
        }
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_bank_mount_progress(
    runtime: *mut AuraliaRuntime,
    mount: u64,
    output: *mut AuraliaBankLoadingProgress,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        if output.is_null() {
            return Err(AuraliaError::InvalidArgument(
                "progress output is null".into(),
            ));
        }
        let state = runtime
            .io
            .lock()
            .map_err(|_| AuraliaError::Internal("FFI I/O mutex poisoned".into()))?;
        let progress = state.mounts.get(RuntimeHandle(mount))?.driver.progress();
        unsafe { *output = loading_progress_to_c(progress) };
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_bank_mount_cancel(
    runtime: *mut AuraliaRuntime,
    mount: u64,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        let (provider, requests, close_file) = {
            let mut state = runtime
                .io
                .lock()
                .map_err(|_| AuraliaError::Internal("FFI I/O mutex poisoned".into()))?;
            let provider = state
                .provider
                .ok_or_else(|| AuraliaError::InvalidArgument("I/O provider is not set".into()))?;
            let (requests, retire_now) = {
                let IoFfiState {
                    scheduler, mounts, ..
                } = &mut *state;
                let mount = mounts.get_mut(RuntimeHandle(mount))?;
                let requests = mount.driver.cancel(scheduler)?;
                if mount.published_bank.is_none() {
                    mount.retiring = true;
                }
                let retire_now = mount.retiring && mount.driver.outstanding() == 0;
                (requests, retire_now)
            };
            let close_file = if retire_now {
                let mut mount = state.mounts.remove(RuntimeHandle(mount))?;
                if mount.file_closed {
                    None
                } else {
                    mount.file_closed = true;
                    Some(mount.file)
                }
            } else {
                None
            };
            (provider, requests, close_file)
        };
        for request in requests {
            let _ =
                unsafe { provider.cancel.expect("validated provider")(provider.user, request.0) };
        }
        if let Some(file) = close_file {
            unsafe { provider.close.expect("validated provider")(provider.user, file) };
        }
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_bank_prepare_all_media(
    runtime: *mut AuraliaRuntime,
    bank: u64,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        let io_mount = runtime
            .banks
            .lock()
            .map_err(|_| AuraliaError::Internal("FFI bank mutex poisoned".into()))?
            .get(&bank)
            .ok_or(AuraliaError::InvalidHandle)?
            .io_mount
            .ok_or_else(|| {
                AuraliaError::InvalidArgument("Bank is not backed by an I/O provider".into())
            })?;
        let (provider, file, issued) = {
            let mut state = runtime
                .io
                .lock()
                .map_err(|_| AuraliaError::Internal("FFI I/O mutex poisoned".into()))?;
            let provider = state
                .provider
                .ok_or_else(|| AuraliaError::InvalidArgument("I/O provider is not set".into()))?;
            let (file, issued) = {
                let IoFfiState {
                    scheduler, mounts, ..
                } = &mut *state;
                let mount = mounts.get_mut(io_mount)?;
                let media_ids = mount
                    .driver
                    .metadata()?
                    .program
                    .media
                    .iter()
                    .map(|descriptor| descriptor.resource_id)
                    .collect::<Vec<_>>();
                for resource_id in media_ids {
                    mount.driver.request_media(resource_id)?;
                }
                (mount.file, mount.driver.pump(scheduler)?)
            };
            for read in &issued {
                state
                    .request_mounts
                    .insert(read.physical.request.0, io_mount);
            }
            (provider, file, issued)
        };
        dispatch_io_reads(runtime, io_mount, provider, file, issued)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_bank_media_ready(
    runtime: *mut AuraliaRuntime,
    bank: u64,
    output_ready: *mut bool,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        if output_ready.is_null() {
            return Err(AuraliaError::InvalidArgument("ready output is null".into()));
        }
        let ready = runtime.control.bank_media_ready(RuntimeHandle(bank))?;
        unsafe { *output_ready = ready };
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_io_complete(
    runtime: *mut AuraliaRuntime,
    request: AuraliaIoRequest,
    result: i32,
    bytes_read: u32,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        let result = match result {
            AURALIA_OK => IoCompletionResult::Ok,
            AURALIA_CANCELED => IoCompletionResult::Canceled,
            AURALIA_IO_ERROR => IoCompletionResult::IoError,
            _ => {
                return Err(AuraliaError::InvalidArgument(
                    "invalid I/O completion result".into(),
                ));
            }
        };
        complete_io_request(runtime, RuntimeHandle(request), result, bytes_read)
    })
}

fn complete_io_request(
    runtime: &AuraliaRuntime,
    request: RuntimeHandle,
    result: IoCompletionResult,
    bytes_read: u32,
) -> crate::AuraliaResult<()> {
    let (
        mount_handle,
        provider,
        file,
        issued,
        publish,
        prepared_media,
        published_bank,
        close_terminal,
    ) = {
        let mut state = runtime
            .io
            .lock()
            .map_err(|_| AuraliaError::Internal("FFI I/O mutex poisoned".into()))?;
        let mount_handle = state
            .request_mounts
            .remove(&request.0)
            .ok_or(AuraliaError::InvalidHandle)?;
        let provider = state
            .provider
            .ok_or_else(|| AuraliaError::InvalidArgument("I/O provider is not set".into()))?;
        let shutting_down = state.shutting_down;
        let issued = {
            let IoFfiState {
                scheduler, mounts, ..
            } = &mut *state;
            mounts
                .get_mut(mount_handle)?
                .driver
                .complete(scheduler, request, result, bytes_read)?
        };
        for read in &issued {
            state
                .request_mounts
                .insert(read.physical.request.0, mount_handle);
        }
        let (file, publish, prepared_media, published_bank, close_terminal, retire_terminal) = {
            let mount = state.mounts.get_mut(mount_handle)?;
            let mut prepared_media = Vec::new();
            if !shutting_down && !mount.retiring {
                while let Some(media) = mount.driver.take_completed_media()? {
                    prepared_media.push(media);
                }
            }
            let publish = if !shutting_down
                && !mount.retiring
                && mount.driver.status() == IoBankMountStatus::Ready
                && mount.published_bank.is_none()
                && !mount.publishing
                && mount.publish_error.is_none()
            {
                mount.publishing = true;
                Some((mount.driver.metadata()?, mount.mount_priority))
            } else {
                None
            };
            let retire_terminal = mount.retiring && mount.driver.outstanding() == 0;
            let close_terminal = (matches!(
                mount.driver.status(),
                IoBankMountStatus::Canceled | IoBankMountStatus::IoError
            ) || retire_terminal)
                && mount.driver.outstanding() == 0
                && !mount.file_closed;
            if close_terminal {
                mount.file_closed = true;
            }
            (
                mount.file,
                publish,
                prepared_media,
                mount.published_bank,
                close_terminal,
                retire_terminal,
            )
        };
        if retire_terminal {
            let _ = state.mounts.remove(mount_handle)?;
        }
        (
            mount_handle,
            provider,
            file,
            issued,
            publish,
            prepared_media,
            published_bank,
            close_terminal,
        )
    };
    runtime.io_idle.notify_all();

    if !prepared_media.is_empty() {
        let bank = published_bank.ok_or_else(|| {
            AuraliaError::Internal("media completed before Bank publication".into())
        })?;
        for media in prepared_media {
            runtime.control.bank_supply_media(bank, media)?;
        }
    }
    if let Some((metadata, mount_priority)) = publish {
        publish_io_metadata(runtime, mount_handle, metadata, mount_priority)?;
    }
    dispatch_io_reads(runtime, mount_handle, provider, file, issued)?;
    if close_terminal {
        unsafe { provider.close.expect("validated provider")(provider.user, file) };
    }
    Ok(())
}

fn publish_io_metadata(
    runtime: &AuraliaRuntime,
    mount_handle: RuntimeHandle,
    metadata: LoadedBankMetadata,
    mount_priority: i32,
) -> crate::AuraliaResult<()> {
    let default_entry = metadata.manifest.default_entry;
    let exports = metadata.manifest.exports.clone();
    let result = runtime.control.mount_program_metadata_only_with_plugins(
        metadata.logical_bank_id,
        metadata.manifest.project_namespace,
        metadata.manifest.dependencies,
        mount_priority,
        metadata.program,
        metadata.plugin_modules,
    );
    match result {
        Ok(bank_handle) => {
            runtime
                .banks
                .lock()
                .map_err(|_| AuraliaError::Internal("FFI bank mutex poisoned".into()))?
                .insert(
                    bank_handle.0,
                    MountedBank {
                        default_entry,
                        exports,
                        io_mount: Some(mount_handle),
                    },
                );
            let mut state = runtime
                .io
                .lock()
                .map_err(|_| AuraliaError::Internal("FFI I/O mutex poisoned".into()))?;
            let mount = state.mounts.get_mut(mount_handle)?;
            mount.published_bank = Some(bank_handle);
            mount.publishing = false;
            Ok(())
        }
        Err(error) => {
            let code = error_code(&error);
            let mut state = runtime
                .io
                .lock()
                .map_err(|_| AuraliaError::Internal("FFI I/O mutex poisoned".into()))?;
            let mount = state.mounts.get_mut(mount_handle)?;
            mount.publish_error = Some(code);
            mount.publishing = false;
            Err(error)
        }
    }
}

fn dispatch_io_reads(
    runtime: &AuraliaRuntime,
    _mount_handle: RuntimeHandle,
    provider: AuraliaIoProviderV1,
    file: AuraliaIoFile,
    issued: Vec<IssuedBankRead>,
) -> crate::AuraliaResult<()> {
    for read in issued {
        let result = unsafe {
            provider.read_async.expect("validated provider")(
                provider.user,
                file,
                read.physical.offset,
                read.physical.size,
                read.physical.destination.cast(),
                read.physical.request.0,
            )
        };
        if result != AURALIA_OK {
            complete_io_request(
                runtime,
                read.physical.request,
                IoCompletionResult::IoError,
                0,
            )?;
        }
    }
    Ok(())
}

fn error_from_result_code(code: i32) -> AuraliaError {
    match code {
        AURALIA_INVALID_ARGUMENT => {
            AuraliaError::InvalidArgument("I/O mount publish failed".into())
        }
        AURALIA_INVALID_HANDLE => AuraliaError::InvalidHandle,
        AURALIA_QUEUE_FULL => AuraliaError::QueueFull,
        AURALIA_RESOURCE_EXHAUSTED => AuraliaError::ResourceExhausted("I/O mount publish"),
        AURALIA_UNSUPPORTED_FEATURE => AuraliaError::UnsupportedFeature(0),
        AURALIA_INVALID_BANK => AuraliaError::InvalidBank("I/O mount publish failed".into()),
        AURALIA_CANCELED => AuraliaError::Canceled,
        AURALIA_IO_ERROR => AuraliaError::IoProvider,
        _ => AuraliaError::Internal("I/O mount publish failed".into()),
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_external_source_create_audio_bytes(
    runtime: *mut AuraliaRuntime,
    descriptor: *const AuraliaAudioBytesDescriptor,
    bytes: *const u8,
    byte_length: usize,
    output: *mut u64,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        let descriptor = unsafe { descriptor.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("descriptor is null".into()))?;
        if descriptor.struct_size < size_of::<AuraliaAudioBytesDescriptor>() as u32
            || bytes.is_null()
            || output.is_null()
            || descriptor.channels == 0
        {
            return Err(AuraliaError::InvalidArgument(
                "invalid audio bytes arguments".into(),
            ));
        }
        let sample_count = descriptor
            .frames
            .checked_mul(descriptor.channels as u64)
            .ok_or(AuraliaError::ResourceExhausted("external sample count"))?;
        let input = unsafe { slice::from_raw_parts(bytes, byte_length) };
        let frames: Vec<f32> = match descriptor.sample_format {
            1 => {
                if byte_length as u64 != sample_count.saturating_mul(4) {
                    return Err(AuraliaError::InvalidArgument(
                        "PCM F32 byte size mismatch".into(),
                    ));
                }
                input
                    .chunks_exact(4)
                    .map(|chunk| f32::from_le_bytes(chunk.try_into().expect("chunk")))
                    .collect()
            }
            2 => {
                if byte_length as u64 != sample_count.saturating_mul(2) {
                    return Err(AuraliaError::InvalidArgument(
                        "PCM S16 byte size mismatch".into(),
                    ));
                }
                input
                    .chunks_exact(2)
                    .map(|chunk| {
                        i16::from_le_bytes(chunk.try_into().expect("chunk")) as f32 / 32768.0
                    })
                    .collect()
            }
            3 => {
                if descriptor.sample_rate != 48_000 || !matches!(descriptor.channels, 1 | 2) {
                    return Err(AuraliaError::InvalidArgument(
                        "Ogg Opus must be 48 kHz mono or stereo".into(),
                    ));
                }
                let (mut decoded, head) = ruopus::decode_ogg_opus(input).map_err(|error| {
                    AuraliaError::InvalidArgument(format!("invalid Ogg Opus bytes: {error}"))
                })?;
                if u32::from(head.channel_count) != descriptor.channels
                    || (decoded.len() as u64) < sample_count
                {
                    return Err(AuraliaError::InvalidArgument(
                        "decoded Opus format/length disagrees with descriptor".into(),
                    ));
                }
                let expected = usize::try_from(sample_count)
                    .map_err(|_| AuraliaError::ResourceExhausted("external Opus samples"))?;
                decoded.truncate(expected);
                decoded
            }
            _ => {
                return Err(AuraliaError::UnsupportedFeature(descriptor.sample_format));
            }
        };
        if frames.iter().any(|sample| !sample.is_finite()) {
            return Err(AuraliaError::InvalidArgument(
                "external audio contains NaN/Inf".into(),
            ));
        }
        let handle = runtime.control.external_source_create_pcm(
            PcmMedia {
                resource_id: ResourceId::ZERO,
                sample_rate: descriptor.sample_rate,
                channels: u16::try_from(descriptor.channels).map_err(|_| {
                    AuraliaError::InvalidArgument("external channel count overflow".into())
                })?,
                frames: Arc::from(frames),
            },
            descriptor.user_data,
        )?;
        unsafe { *output = handle.0 };
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_external_source_create_audio_stream(
    runtime: *mut AuraliaRuntime,
    descriptor: *const AuraliaAudioStreamDescriptor,
    output: *mut u64,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        let descriptor = unsafe { descriptor.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("descriptor is null".into()))?;
        if descriptor.struct_size < size_of::<AuraliaAudioStreamDescriptor>() as u32
            || output.is_null()
        {
            return Err(AuraliaError::InvalidArgument(
                "invalid AudioStream arguments".into(),
            ));
        }
        let handle = runtime.control.external_source_create_audio_stream(
            descriptor.sample_rate,
            u16::try_from(descriptor.channels)
                .map_err(|_| AuraliaError::InvalidArgument("channel count overflow".into()))?,
            descriptor.capacity_frames,
            descriptor.user_data,
        )?;
        unsafe { *output = handle.0 };
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_audio_stream_write_f32(
    runtime: *mut AuraliaRuntime,
    stream: u64,
    interleaved: *const f32,
    sample_count: usize,
    output_frames_written: *mut u32,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        if (interleaved.is_null() && sample_count != 0) || output_frames_written.is_null() {
            return Err(AuraliaError::InvalidArgument(
                "invalid AudioStream write arguments".into(),
            ));
        }
        let samples = if sample_count == 0 {
            &[]
        } else {
            unsafe { slice::from_raw_parts(interleaved, sample_count) }
        };
        let written = runtime
            .control
            .external_audio_stream_write(RuntimeHandle(stream), samples)?;
        unsafe { *output_frames_written = written };
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_audio_stream_close(
    runtime: *mut AuraliaRuntime,
    stream: u64,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        runtime
            .control
            .external_audio_stream_close(RuntimeHandle(stream))
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_external_source_create_event_stream(
    runtime: *mut AuraliaRuntime,
    descriptor: *const AuraliaEventStreamDescriptor,
    output: *mut u64,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        let descriptor = unsafe { descriptor.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("descriptor is null".into()))?;
        if descriptor.struct_size < size_of::<AuraliaEventStreamDescriptor>() as u32
            || output.is_null()
        {
            return Err(AuraliaError::InvalidArgument(
                "invalid EventStream arguments".into(),
            ));
        }
        let handle = runtime.control.external_source_create_event_stream(
            descriptor.capacity_events,
            descriptor.user_data,
        )?;
        unsafe { *output = handle.0 };
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_event_stream_enqueue(
    runtime: *mut AuraliaRuntime,
    stream: u64,
    time_domain: u32,
    block_start: u64,
    block_frames: u32,
    records: *const AuraliaEventRecordV1,
    record_count: usize,
    output_events_written: *mut u32,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        if (records.is_null() && record_count != 0) || output_events_written.is_null() {
            return Err(AuraliaError::InvalidArgument(
                "invalid EventStream enqueue arguments".into(),
            ));
        }
        let time_domain = match time_domain {
            1 => ExternalEventTimeDomain::RuntimeSampleTime,
            2 => ExternalEventTimeDomain::EventLocal,
            _ => {
                return Err(AuraliaError::InvalidArgument(
                    "invalid EventStream time domain".into(),
                ));
            }
        };
        let records = if record_count == 0 {
            &[]
        } else {
            unsafe { slice::from_raw_parts(records, record_count) }
        };
        if records.iter().any(|record| record.reserved != 0) {
            return Err(AuraliaError::InvalidArgument(
                "EventStream reserved field must be zero".into(),
            ));
        }
        let events: Vec<_> = records
            .iter()
            .map(|record| WasmEvent {
                event_type: record.event_type,
                flags: record.flags,
                sample_offset: record.sample_offset,
                note_or_target_id: record.note_or_target_id,
                value0: record.value0,
                value1: record.value1,
                id: record.id,
            })
            .collect();
        let written = runtime.control.external_event_stream_enqueue(
            RuntimeHandle(stream),
            time_domain,
            block_start,
            block_frames,
            &events,
        )?;
        unsafe { *output_events_written = written };
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_event_stream_close(
    runtime: *mut AuraliaRuntime,
    stream: u64,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        runtime
            .control
            .external_event_stream_close(RuntimeHandle(stream))
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_event_bind_external_source(
    runtime: *mut AuraliaRuntime,
    event: u64,
    slot_id: *const u8,
    source: u64,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        runtime.control.event_bind_external(
            RuntimeHandle(event),
            unsafe { read_resource_id(slot_id) }?,
            RuntimeHandle(source),
        )
    })
}

event_call!(auralia_external_source_release, external_source_release);

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_event_stop(
    runtime: *mut AuraliaRuntime,
    event: u64,
    fade_ticks: u64,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        runtime
            .control
            .event_stop(RuntimeHandle(event), TimeTick(fade_ticks))
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_event_pause(
    runtime: *mut AuraliaRuntime,
    event: u64,
    paused: bool,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        runtime.control.event_pause(RuntimeHandle(event), paused)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_event_seek(
    runtime: *mut AuraliaRuntime,
    event: u64,
    position_ticks: u64,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        runtime
            .control
            .event_seek(RuntimeHandle(event), TimeTick(position_ticks))
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_event_get_state(
    runtime: *mut AuraliaRuntime,
    event: u64,
    output: *mut u32,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        if output.is_null() {
            return Err(AuraliaError::InvalidArgument("output is null".into()));
        }
        let state = runtime.control.event_get_state(RuntimeHandle(event))?;
        unsafe { *output = state as u32 };
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_event_get_position(
    runtime: *mut AuraliaRuntime,
    event: u64,
    output: *mut u64,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        if output.is_null() {
            return Err(AuraliaError::InvalidArgument("output is null".into()));
        }
        unsafe { *output = runtime.control.event_get_position(RuntimeHandle(event))?.0 };
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_event_get_duration_hint(
    runtime: *mut AuraliaRuntime,
    event: u64,
    output: *mut u64,
    known: *mut bool,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        if output.is_null() || known.is_null() {
            return Err(AuraliaError::InvalidArgument("output is null".into()));
        }
        match runtime
            .control
            .event_get_duration_hint(RuntimeHandle(event))?
        {
            Some(value) => unsafe {
                *output = value.0;
                *known = true
            },
            None => unsafe {
                *output = 0;
                *known = false
            },
        }
        Ok(())
    })
}

unsafe fn read_resource_id(pointer: *const u8) -> crate::AuraliaResult<ResourceId> {
    if pointer.is_null() {
        return Err(AuraliaError::InvalidArgument("ResourceId is null".into()));
    }
    Ok(ResourceId(
        unsafe { slice::from_raw_parts(pointer, 16) }
            .try_into()
            .expect("length"),
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_category_set_gain(
    runtime: *mut AuraliaRuntime,
    category: *const u8,
    gain_db: f32,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        runtime
            .control
            .set_category_gain(unsafe { read_resource_id(category) }?, gain_db)
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_category_set_paused(
    runtime: *mut AuraliaRuntime,
    category: *const u8,
    paused: bool,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        runtime
            .control
            .set_category_paused(unsafe { read_resource_id(category) }?, paused)
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_category_stop(
    runtime: *mut AuraliaRuntime,
    category: *const u8,
    fade_ticks: u64,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        runtime
            .control
            .stop_category(unsafe { read_resource_id(category) }?, TimeTick(fade_ticks))
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_snapshot_apply(
    runtime: *mut AuraliaRuntime,
    bank: u64,
    snapshot: *const u8,
    weight: f32,
    fade_ticks: u64,
    output: *mut u64,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        if output.is_null() {
            return Err(AuraliaError::InvalidArgument("output is null".into()));
        }
        let handle = runtime.control.snapshot_apply(
            RuntimeHandle(bank),
            unsafe { read_resource_id(snapshot) }?,
            weight,
            TimeTick(fade_ticks),
        )?;
        unsafe { *output = handle.0 };
        Ok(())
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_snapshot_set_weight(
    runtime: *mut AuraliaRuntime,
    snapshot: u64,
    weight: f32,
    fade_ticks: u64,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        runtime
            .control
            .snapshot_set_weight(RuntimeHandle(snapshot), weight, TimeTick(fade_ticks))
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_snapshot_release(
    runtime: *mut AuraliaRuntime,
    snapshot: u64,
    fade_ticks: u64,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        runtime
            .control
            .snapshot_release(RuntimeHandle(snapshot), TimeTick(fade_ticks))
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_runtime_set_callback(
    runtime: *mut AuraliaRuntime,
    callback: AuraliaCallback,
    user: *mut c_void,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        *runtime
            .callback
            .lock()
            .map_err(|_| AuraliaError::Internal("FFI callback mutex poisoned".into()))? =
            (callback, user as usize);
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_runtime_dispatch_callbacks(runtime: *mut AuraliaRuntime) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        let (callback, user) = *runtime
            .callback
            .lock()
            .map_err(|_| AuraliaError::Internal("FFI callback mutex poisoned".into()))?;
        runtime.control.dispatch_callbacks(|record| {
            if let Some(callback) = callback {
                let c = callback_to_c(record);
                unsafe { callback(&c, user as *mut c_void) };
            }
        });
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_runtime_diagnostic_count(
    runtime: *mut AuraliaRuntime,
    output: *mut u32,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        if output.is_null() {
            return Err(AuraliaError::InvalidArgument("output is null".into()));
        }
        unsafe {
            *output = u32::try_from(runtime.control.diagnostic_count())
                .map_err(|_| AuraliaError::ResourceExhausted("diagnostic count"))?
        };
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_runtime_get_sample_time(
    runtime: *mut AuraliaRuntime,
    output: *mut u64,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        let output = unsafe { output.as_mut() }
            .ok_or(AuraliaError::InvalidArgument("output is null".into()))?;
        *output = runtime.control.runtime_sample_time();
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_runtime_voice_decision_count(
    runtime: *mut AuraliaRuntime,
    output: *mut u32,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        let output = unsafe { output.as_mut() }
            .ok_or(AuraliaError::InvalidArgument("output is null".into()))?;
        *output = u32::try_from(runtime.control.voice_decision_count())
            .map_err(|_| AuraliaError::ResourceExhausted("voice decision count"))?;
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_runtime_pop_voice_decision(
    runtime: *mut AuraliaRuntime,
    output: *mut AuraliaVoiceDecisionRecord,
    present: *mut bool,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        let output = unsafe { output.as_mut() }
            .ok_or(AuraliaError::InvalidArgument("output is null".into()))?;
        let present = unsafe { present.as_mut() }
            .ok_or(AuraliaError::InvalidArgument("present is null".into()))?;
        let Some(decision) = runtime.control.pop_voice_decision() else {
            *present = false;
            return Ok(());
        };
        *output = AuraliaVoiceDecisionRecord {
            struct_size: size_of::<AuraliaVoiceDecisionRecord>() as u32,
            kind: match decision.kind {
                VoiceDecisionKind::Reject => 1,
                VoiceDecisionKind::Kill => 2,
                VoiceDecisionKind::Virtualize => 3,
                VoiceDecisionKind::Promote => 4,
            },
            reason: decision.reason,
            reserved: 0,
            runtime_sample_time: decision.runtime_sample_time,
            victim_resource_id: decision.victim.0,
            winner_resource_id: decision.winner.0,
            victim_handle: decision.victim_handle.0,
            winner_handle: decision.winner_handle.0,
            victim_priority: u32::from(decision.victim_priority),
            winner_priority: u32::from(decision.winner_priority),
            victim_audibility_q8: decision.victim_audibility_q8,
            winner_audibility_q8: decision.winner_audibility_q8,
            victim_start: decision.victim_start,
            winner_start: decision.winner_start,
            victim_serial: decision.victim_serial,
            winner_serial: decision.winner_serial,
        };
        *present = true;
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_debug_set_live_tuning_f32(
    runtime: *mut AuraliaRuntime,
    resource_id: *const u8,
    property_id: u16,
    value: f32,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        runtime.control.set_live_tuning(
            unsafe { read_resource_id(resource_id) }?,
            crate::property::PropertyId(property_id),
            value,
        )
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_debug_remove_live_tuning(
    runtime: *mut AuraliaRuntime,
    resource_id: *const u8,
    property_id: u16,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        runtime.control.remove_live_tuning(
            unsafe { read_resource_id(resource_id) }?,
            crate::property::PropertyId(property_id),
        )
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_debug_clear_live_tuning(runtime: *mut AuraliaRuntime) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        runtime.control.clear_live_tuning()
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_debug_reset_faulted_plugin(
    runtime: *mut AuraliaRuntime,
    plugin_id: *const u8,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        runtime
            .control
            .debug_reset_faulted_plugin(unsafe { read_resource_id(plugin_id) }?)
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn auralia_runtime_pop_diagnostic(
    runtime: *mut AuraliaRuntime,
    output: *mut AuraliaDiagnosticRecord,
    present: *mut bool,
) -> i32 {
    ffi(|| {
        let runtime = unsafe { runtime.as_ref() }
            .ok_or(AuraliaError::InvalidArgument("runtime is null".into()))?;
        if output.is_null() || present.is_null() {
            return Err(AuraliaError::InvalidArgument("output is null".into()));
        }
        let Some(diagnostic) = runtime.control.pop_diagnostic() else {
            unsafe { *present = false };
            return Ok(());
        };
        unsafe {
            *output = AuraliaDiagnosticRecord {
                struct_size: size_of::<AuraliaDiagnosticRecord>() as u32,
                severity: match diagnostic.severity {
                    Severity::Error => 1,
                    Severity::Warning => 2,
                    Severity::Info => 3,
                },
                code: diagnostic.code,
                classification: match diagnostic.classification {
                    DiagnosticClass::Recoverable => 1,
                    DiagnosticClass::InstanceFatal => 2,
                    DiagnosticClass::RuntimeFatal => 3,
                },
                runtime_sample_time: diagnostic.runtime_sample_time,
                handle: diagnostic
                    .runtime_handle
                    .unwrap_or(RuntimeHandle::INVALID)
                    .0,
                resource_id: diagnostic.resource_id.unwrap_or(ResourceId::ZERO).0,
                message_template_id: diagnostic.message_template_id,
                reserved: 0,
                numeric_context: diagnostic.numeric_context,
            };
            *present = true;
        }
        Ok(())
    })
}

fn callback_to_c(record: CallbackRecord) -> AuraliaCallbackRecord {
    AuraliaCallbackRecord {
        struct_size: size_of::<AuraliaCallbackRecord>() as u32,
        callback_type: match record.callback_type {
            CallbackType::EventStarted => 1,
            CallbackType::EventFinished => 2,
            CallbackType::Marker => 3,
            CallbackType::User => 4,
            CallbackType::Trigger => 5,
            CallbackType::BankFreed => 6,
            CallbackType::SnapshotFinished => 7,
            CallbackType::ExternalReleased => 8,
        },
        runtime_sample_time: record.runtime_sample_time,
        handle: record.handle.0,
        resource_id: record.resource_id.0,
        marker_or_user_id: record.marker_or_user_id,
        flags: record.flags,
        user_data: record.user_data,
    }
}

fn loading_progress_to_c(progress: BankLoadingProgress) -> AuraliaBankLoadingProgress {
    let mut flags = 0;
    if progress.bytes_total.is_some() {
        flags |= 1;
    }
    if progress.resources_total.is_some() {
        flags |= 2;
    }
    AuraliaBankLoadingProgress {
        struct_size: size_of::<AuraliaBankLoadingProgress>() as u32,
        stage: progress.stage as u32,
        bytes_loaded: progress.bytes_loaded,
        bytes_total: progress.bytes_total.unwrap_or(0),
        resources_ready: progress.resources_ready,
        resources_total: progress.resources_total.unwrap_or(0),
        flags,
        reserved: 0,
    }
}

fn ffi(function: impl FnOnce() -> crate::AuraliaResult<()>) -> i32 {
    match catch_unwind(AssertUnwindSafe(function)) {
        Ok(Ok(())) => AURALIA_OK,
        Ok(Err(error)) => error_code(&error),
        Err(_) => AURALIA_INTERNAL_ERROR,
    }
}
fn error_code(error: &AuraliaError) -> i32 {
    match error {
        AuraliaError::InvalidArgument(_) | AuraliaError::InvalidUuid(_) => AURALIA_INVALID_ARGUMENT,
        AuraliaError::InvalidHandle => AURALIA_INVALID_HANDLE,
        AuraliaError::QueueFull => AURALIA_QUEUE_FULL,
        AuraliaError::ResourceExhausted(_) => AURALIA_RESOURCE_EXHAUSTED,
        AuraliaError::UnsupportedFeature(_) => AURALIA_UNSUPPORTED_FEATURE,
        AuraliaError::InvalidBank(_) | AuraliaError::InvalidStructuredData(_) => {
            AURALIA_INVALID_BANK
        }
        AuraliaError::Canceled => AURALIA_CANCELED,
        AuraliaError::IoProvider | AuraliaError::Io(_) => AURALIA_IO_ERROR,
        _ => AURALIA_INTERNAL_ERROR,
    }
}

fn runtime_from_config(c: &AuraliaRuntimeConfig) -> crate::AuraliaResult<RuntimeConfig> {
    let output_layout = match c.output_layout {
        1 => OutputLayout::Mono,
        2 => OutputLayout::Stereo,
        6 => OutputLayout::Surround51,
        8 => OutputLayout::Surround71,
        12 => OutputLayout::Surround714,
        _ => {
            return Err(AuraliaError::InvalidArgument(
                "invalid output layout".into(),
            ));
        }
    };
    Ok(RuntimeConfig {
        sample_rate: c.sample_rate,
        max_block_frames: c.max_block_frames,
        output_layout,
        max_bank_handles: c.max_bank_handles,
        max_scope_handles: c.max_scope_handles,
        max_event_instances: c.max_event_instances,
        max_logical_voices: c.max_logical_voices,
        max_physical_voices: c.max_physical_voices,
        max_snapshot_instances: c.max_snapshot_instances,
        max_actions_per_block: c.max_actions_per_block,
        command_queue_capacity: c.command_queue_capacity,
        callback_queue_capacity: c.callback_queue_capacity,
        critical_callback_capacity: c.critical_callback_capacity,
        diagnostic_queue_capacity: c.diagnostic_queue_capacity,
        profiler_queue_capacity: c.profiler_queue_capacity,
        max_io_requests: c.max_io_requests,
        random_seed: c.random_seed,
        ..RuntimeConfig::default()
    })
}
fn config_from_runtime(c: &RuntimeConfig) -> AuraliaRuntimeConfig {
    AuraliaRuntimeConfig {
        struct_size: size_of::<AuraliaRuntimeConfig>() as u32,
        abi_version: RUNTIME_ABI_VERSION,
        sample_rate: c.sample_rate,
        max_block_frames: c.max_block_frames,
        output_layout: c.output_layout.channels() as u32,
        max_bank_handles: c.max_bank_handles,
        max_scope_handles: c.max_scope_handles,
        max_event_instances: c.max_event_instances,
        max_logical_voices: c.max_logical_voices,
        max_physical_voices: c.max_physical_voices,
        max_snapshot_instances: c.max_snapshot_instances,
        max_actions_per_block: c.max_actions_per_block,
        command_queue_capacity: c.command_queue_capacity,
        callback_queue_capacity: c.callback_queue_capacity,
        critical_callback_capacity: c.critical_callback_capacity,
        diagnostic_queue_capacity: c.diagnostic_queue_capacity,
        profiler_queue_capacity: c.profiler_queue_capacity,
        max_io_requests: c.max_io_requests,
        random_seed: c.random_seed,
    }
}
