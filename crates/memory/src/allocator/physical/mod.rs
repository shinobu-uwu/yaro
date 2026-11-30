use crate::address::PhysicalAddress;

pub mod bitmap;

/// Allocates and releases individual physical memory frames.
pub trait FrameAllocator {
    /// Returns the base address of a free frame, or `None` if none are available.
    /// The frame must be aligned to the allocator's frame size and exclusively
    /// allocated until released. Its contents are not guaranteed to be zeroed.
    fn allocate(&mut self) -> Option<PhysicalAddress>;

    /// Releases a frame previously allocated by this allocator for reuse.
    ///
    /// # Safety
    /// The caller must own the live frame returned by this allocator and release
    /// it exactly once. All users of the old allocation, including devices,
    /// must be finished with it. Any mappings specific to the old allocation
    /// must be removed and their translations invalidated on all affected CPUs.
    unsafe fn deallocate(&mut self, frame: PhysicalAddress);
}
