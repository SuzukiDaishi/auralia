use auralia::wasm::{WasmEvent, WasmPluginInstance, WasmTransportState};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
};

struct CountingAllocator;
static COUNT_ALLOCATIONS: AtomicBool = AtomicBool::new(false);
static ALLOCATION_COUNT: AtomicUsize = AtomicUsize::new(0);
static DEALLOCATION_COUNT: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNT_ALLOCATIONS.load(Ordering::Relaxed) {
            ALLOCATION_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if COUNT_ALLOCATIONS.load(Ordering::Relaxed) {
            ALLOCATION_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if COUNT_ALLOCATIONS.load(Ordering::Relaxed) {
            DEALLOCATION_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if COUNT_ALLOCATIONS.load(Ordering::Relaxed) {
            ALLOCATION_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL_ALLOCATOR: CountingAllocator = CountingAllocator;

fn passthrough_module() -> Vec<u8> {
    let mut layout = [0_u8; 96];
    let mut put = |offset: usize, value: u32| {
        layout[offset..offset + 4].copy_from_slice(&value.to_le_bytes())
    };
    put(0, 128);
    put(4, 256);
    put(8, 384);
    put(12, 4);
    put(16, 512);
    put(20, 4);
    put(24, 640);
    put(28, 8);
    put(32, 8);
    put(36, 8);
    put(40, 1);
    put(44, 1);
    put(72, 648);
    let escaped = layout
        .iter()
        .map(|byte| format!("\\{byte:02x}"))
        .collect::<String>();
    wat::parse_str(format!(
        r#"(module
          (memory (export "memory") 1)
          (data (i32.const 0) "{escaped}")
          (func (export "auralia_abi_version") (result i32) i32.const 1)
          (func (export "auralia_plugin_kind") (result i32) i32.const 1)
          (func (export "auralia_create") (result i32) i32.const 1)
          (func (export "auralia_destroy") (param i32))
          (func (export "auralia_prepare") (param i32 i32 i32 i32 i32) (result i32) i32.const 0)
          (func (export "auralia_layout_ptr") (param i32) (result i32) i32.const 0)
          (func (export "auralia_process") (param i32 i32 i32) (result i32)
            i32.const 256 i32.const 128 local.get 1 i32.const 4 i32.mul memory.copy
            i32.const 640 i32.const 0 i32.store
            i32.const 0)
          (func (export "auralia_reset") (param i32)))"#
    ))
    .unwrap()
}

#[test]
fn wasm_process_into_does_not_allocate() {
    let wasm = passthrough_module();
    let mut plugin = WasmPluginInstance::new(&wasm, 48_000, 8, 1, 1, 100_000).unwrap();
    let input = [0.25, 0.5, -0.25, -0.5];
    let mut audio = [0.0_f32; 4];
    let mut events = [WasmEvent::default(); 4];
    let warmup = plugin.process_into(4, &input, &[], &mut audio, &mut events);
    assert!(!warmup.faulted);

    ALLOCATION_COUNT.store(0, Ordering::Relaxed);
    DEALLOCATION_COUNT.store(0, Ordering::Relaxed);
    COUNT_ALLOCATIONS.store(true, Ordering::SeqCst);
    let status = plugin.process_into_with_transport(
        4,
        &input,
        &[],
        WasmTransportState {
            runtime_sample_start: 256,
            event_local_sample_start: 64,
            ..WasmTransportState::default()
        },
        &mut audio,
        &mut events,
    );
    COUNT_ALLOCATIONS.store(false, Ordering::SeqCst);

    assert!(!status.faulted);
    assert_eq!(audio, input);
    assert_eq!(ALLOCATION_COUNT.load(Ordering::Relaxed), 0);
    assert_eq!(DEALLOCATION_COUNT.load(Ordering::Relaxed), 0);
}
