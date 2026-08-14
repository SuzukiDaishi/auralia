use auralia::webclap_runtime::{WebClapEvent, WebClapInstance, WebClapKind};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    fs,
    path::PathBuf,
};

struct CountingAllocator;

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        COUNTING.with(|counting| {
            if counting.get() {
                ALLOCATIONS.with(|count| count.set(count.get() + 1));
            }
        });
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

#[test]
fn webclap_process_path_is_allocation_free_after_activate() {
    let wasm = fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/webclap/z-audio-simple-synth.wclap/module.wasm"),
    )
    .unwrap();
    let mut plugin =
        WebClapInstance::new(&wasm, WebClapKind::Instrument, 48_000, 128, 50_000_000).unwrap();
    let events = [WebClapEvent::NoteOn {
        sample_offset: 0,
        channel: 0,
        key: 60,
        velocity: 0.8,
    }];
    let mut output = [0.0_f32; 256];
    assert!(plugin.process_into(128, &[], &events, &mut output));

    ALLOCATIONS.with(|count| count.set(0));
    COUNTING.with(|counting| counting.set(true));
    let processed = plugin.process_into(128, &[], &[], &mut output);
    COUNTING.with(|counting| counting.set(false));

    assert!(processed);
    assert_eq!(ALLOCATIONS.with(Cell::get), 0);
}
