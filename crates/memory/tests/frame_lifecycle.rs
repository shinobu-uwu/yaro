use yaro_memory::address::PhysicalAddress;
use yaro_memory::allocator::physical::FrameAllocator;
use yaro_memory::memory_map::{MemoryRegion, MemoryType};
use yaro_memory::{FRAME_ALLOCATOR, PAGE_SIZE};

#[test]
fn repeated_init_preserves_a_live_frame_until_release() {
    let frame = PhysicalAddress::new(PAGE_SIZE);
    let map = || {
        [MemoryRegion {
            base: frame,
            len: PAGE_SIZE,
            memory_type: MemoryType::Usable,
        }]
    };

    yaro_memory::init(0, map());
    let allocated = FRAME_ALLOCATOR.lock().allocate().expect("one free frame");
    assert_eq!(allocated, frame);

    yaro_memory::init(PAGE_SIZE, map());
    assert_eq!(yaro_memory::hhdm_offset(), 0);
    let mut allocator = FRAME_ALLOCATOR.lock();
    assert_eq!(allocator.allocate(), None);

    // SAFETY: The test owns this frame and has never mapped or accessed it.
    unsafe { allocator.deallocate(allocated) };
    assert_eq!(allocator.allocate(), Some(frame));
}
