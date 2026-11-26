use spin::Once;
use yaro_memory::paging::{arch::x64::X86Arch, mapper::PageMapper};

use crate::x64::{device::apic::LocalApic, port::outb};

pub mod apic;
pub mod pit;
pub mod tsc;

// This handle stores the register access mode. Each access targets this CPU's LAPIC.
static LAPIC: Once<LocalApic> = Once::new();

/// Initializes the boot CPU's LAPIC with its timer masked.
///
/// # Safety
/// Call once at ring 0 with local interrupts disabled, memory initialized,
/// exclusive access to the kernel page tables, and the architecture IDT loaded.
pub unsafe fn init(mapper: &mut PageMapper<X86Arch>) {
    assert!(LocalApic::is_supported(), "Local APIC is required");
    // SAFETY: Early boot has exclusive access to both legacy PICs. Mask all
    // their IRQs before enabling CPU interrupts; no PIC handlers are installed.
    unsafe {
        outb(0x21, 0xFF);
        outb(0xA1, 0xFF);
    }

    // SAFETY: The boot CPU has exclusive access to the page tables and LAPIC.
    // Interrupts stay disabled until the initialized handle is published.
    LAPIC.call_once(|| unsafe { LocalApic::init(mapper) });
}

pub(crate) fn timer_tick() {
    let lapic = LAPIC.get().expect("Local APIC is not initialized");
    // SAFETY: The initialized LAPIC delivered this timer interrupt on this CPU.
    unsafe { lapic.eoi() };
}
