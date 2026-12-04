#![no_std]

use spin::{Mutex, MutexGuard, Once};

use crate::{
    allocator::physical::{FrameAllocator, bitmap::BitmapAllocator},
    memory_map::MemoryRegion,
    paging::{Arch, CurrentArch, mapper::PageMapper},
};

pub mod address;
pub mod allocator;
pub mod memory_map;
pub mod paging;

pub const PAGE_SIZE: usize = CurrentArch::PAGE_SIZE;

static HHDM_OFFSET: Once<usize> = Once::new();
static FRAME_ALLOCATOR: Mutex<BitmapAllocator> = Mutex::new(BitmapAllocator::new());
static PAGE_MAPPER: Once<Mutex<PageMapper<CurrentArch>>> = Once::new();

/// Initializes the frame allocator and publishes the direct-map offset once.
pub fn init(hhdm_offset: usize, memory_map: impl IntoIterator<Item = MemoryRegion>) {
    FRAME_ALLOCATOR.lock().init(memory_map);
    HHDM_OFFSET.call_once(|| hhdm_offset);
    PAGE_MAPPER.call_once(|| Mutex::new(PageMapper::new()));
}

pub fn hhdm_offset() -> usize {
    *HHDM_OFFSET.get().expect("Memory subsystem not initialized")
}

pub fn frame_allocator() -> MutexGuard<'static, impl FrameAllocator> {
    FRAME_ALLOCATOR.lock()
}

pub fn page_mapper() -> MutexGuard<'static, PageMapper<CurrentArch>> {
    PAGE_MAPPER
        .get()
        .expect("Page Mapper not initialized")
        .lock()
}
