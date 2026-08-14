use auralia::{
    error::AuraliaError,
    io::{
        IoAlignment, IoBankMountDriver, IoBankMountStatus, IoCompletion, IoCompletionResult,
        IoScheduler,
    },
};
use std::ffi::{c_char, c_void};

struct DeferredIoProvider {
    request: u64,
    size: u32,
    cancels: u32,
    closes: u32,
}

unsafe extern "C" fn deferred_open(
    _user: *mut c_void,
    _locator: *const c_char,
    output: *mut u64,
) -> i32 {
    unsafe { *output = 77 };
    auralia::ffi::AURALIA_OK
}

unsafe extern "C" fn deferred_read(
    user: *mut c_void,
    _file: u64,
    _offset: u64,
    size: u32,
    _destination: *mut c_void,
    request: u64,
) -> i32 {
    let provider = unsafe { &mut *user.cast::<DeferredIoProvider>() };
    provider.request = request;
    provider.size = size;
    auralia::ffi::AURALIA_OK
}

unsafe extern "C" fn deferred_cancel(user: *mut c_void, _request: u64) -> i32 {
    unsafe { &mut *user.cast::<DeferredIoProvider>() }.cancels += 1;
    auralia::ffi::AURALIA_OK
}

unsafe extern "C" fn deferred_close(user: *mut c_void, _file: u64) {
    unsafe { &mut *user.cast::<DeferredIoProvider>() }.closes += 1;
}

#[test]
fn aligned_io_completion_is_exactly_once_and_slices_logical_range() {
    let mut scheduler = IoScheduler::new(
        2,
        IoAlignment {
            offset: 16,
            size: 8,
            destination: 32,
        },
    )
    .unwrap();
    let read = scheduler.begin(7, 19, 5).unwrap();
    assert_eq!(read.offset, 16);
    assert_eq!(read.size, 8);
    assert_eq!(read.destination as usize % 32, 0);
    let physical: Vec<u8> = (0..8).collect();
    unsafe { std::ptr::copy_nonoverlapping(physical.as_ptr(), read.destination, physical.len()) };
    assert_eq!(
        scheduler
            .complete(read.request, IoCompletionResult::Ok, 8, 7)
            .unwrap(),
        IoCompletion::Data {
            logical_offset: 19,
            bytes: vec![3, 4, 5, 6, 7],
        }
    );
    assert!(matches!(
        scheduler.complete(read.request, IoCompletionResult::Ok, 8, 7),
        Err(AuraliaError::InvalidHandle)
    ));
}

#[test]
fn cancel_still_requires_completion_and_old_generation_is_discarded() {
    let mut scheduler = IoScheduler::new(
        1,
        IoAlignment {
            offset: 0,
            size: 0,
            destination: 0,
        },
    )
    .unwrap();
    let request = scheduler.begin(1, 0, 4).unwrap();
    assert!(scheduler.begin(1, 4, 4).is_err());
    scheduler.cancel(request.request).unwrap();
    assert_eq!(scheduler.outstanding(), 1);
    assert_eq!(
        scheduler
            .complete(request.request, IoCompletionResult::Ok, 4, 2)
            .unwrap(),
        IoCompletion::LateGenerationDiscarded
    );
    assert_eq!(scheduler.outstanding(), 0);
}

#[test]
fn bank_mount_cancel_accepts_and_discards_late_completion() {
    let mut scheduler = IoScheduler::new(
        1,
        IoAlignment {
            offset: 1,
            size: 1,
            destination: 1,
        },
    )
    .unwrap();
    let mut mount = IoBankMountDriver::new(None);
    let request = mount.pump(&mut scheduler).unwrap().remove(0).physical;
    assert_eq!(mount.cancel(&mut scheduler).unwrap(), [request.request]);
    assert_eq!(mount.status(), IoBankMountStatus::Canceled);
    assert_eq!(scheduler.outstanding(), 1);
    assert!(
        mount
            .complete(
                &mut scheduler,
                request.request,
                IoCompletionResult::Ok,
                request.size,
            )
            .unwrap()
            .is_empty()
    );
    assert_eq!(scheduler.outstanding(), 0);
    assert_eq!(mount.outstanding(), 0);
}

#[test]
fn ffi_bank_mount_cancel_closes_after_late_completion_exactly_once() {
    use auralia::ffi::*;
    let mut config = std::mem::MaybeUninit::<AuraliaRuntimeConfig>::uninit();
    assert_eq!(
        unsafe { auralia_runtime_config_init(config.as_mut_ptr()) },
        AURALIA_OK
    );
    let config = unsafe { config.assume_init() };
    let mut runtime = std::ptr::null_mut();
    assert_eq!(
        unsafe { auralia_runtime_create(&config, &mut runtime) },
        AURALIA_OK
    );
    let mut context = DeferredIoProvider {
        request: 0,
        size: 0,
        cancels: 0,
        closes: 0,
    };
    let provider = AuraliaIoProviderV1 {
        struct_size: std::mem::size_of::<AuraliaIoProviderV1>() as u32,
        offset_alignment: 1,
        size_alignment: 1,
        destination_alignment: 8,
        user: (&mut context as *mut DeferredIoProvider).cast(),
        open: Some(deferred_open),
        read_async: Some(deferred_read),
        cancel: Some(deferred_cancel),
        close: Some(deferred_close),
    };
    assert_eq!(
        unsafe { auralia_runtime_set_io_provider(runtime, &provider) },
        AURALIA_OK
    );
    let mut mount = 0;
    assert_eq!(
        unsafe {
            auralia_bank_mount_io(
                runtime,
                b"deferred.abank".as_ptr(),
                b"deferred.abank".len(),
                0,
                &mut mount,
            )
        },
        AURALIA_OK
    );
    assert_ne!(context.request, 0);
    assert_eq!(
        unsafe { auralia_bank_mount_cancel(runtime, mount) },
        AURALIA_OK
    );
    assert_eq!(context.cancels, 1);
    assert_eq!(context.closes, 0);
    assert_eq!(
        unsafe { auralia_io_complete(runtime, context.request, AURALIA_OK, context.size) },
        AURALIA_OK
    );
    assert_eq!(context.closes, 1);
    let mut complete = false;
    let mut bank = 0;
    assert_eq!(
        unsafe { auralia_bank_mount_poll(runtime, mount, &mut complete, &mut bank) },
        AURALIA_INVALID_HANDLE
    );
    unsafe { auralia_runtime_destroy(runtime) };
    assert_eq!(context.closes, 1);
}
