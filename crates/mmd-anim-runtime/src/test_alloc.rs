use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};

static TEST_ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static COUNT_TEST_ALLOCATIONS: Cell<bool> = const { Cell::new(false) };
}

struct TestCountingAllocator;

fn record_test_allocation() {
    if COUNT_TEST_ALLOCATIONS.try_with(Cell::get).unwrap_or(false) {
        TEST_ALLOCATIONS.fetch_add(1, AtomicOrdering::Relaxed);
    }
}

unsafe impl GlobalAlloc for TestCountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record_test_allocation();
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record_test_allocation();
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record_test_allocation();
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static TEST_GLOBAL_ALLOCATOR: TestCountingAllocator = TestCountingAllocator;

pub fn count_test_allocations(f: impl FnOnce()) -> usize {
    COUNT_TEST_ALLOCATIONS.with(|enabled| {
        enabled.set(false);
        TEST_ALLOCATIONS.store(0, AtomicOrdering::Relaxed);
        enabled.set(true);
        f();
        enabled.set(false);
    });
    TEST_ALLOCATIONS.load(AtomicOrdering::Relaxed)
}
