use core::time::Duration;

use spin::Once;
use yaro_log::info;
use yaro_memory::paging::{arch::x64::X86Arch, mapper::PageMapper};
use yaro_time::{Frequency, Instant};

use crate::x64::{
    device::apic::{LocalApic, TIMER_VECTOR},
    port::outb,
};

pub mod apic;
pub mod pit;
pub mod tsc;

// This handle stores the register access mode. Each access targets this CPU's LAPIC.
static LAPIC: Once<LocalApic> = Once::new();
const LAPIC_FREQUENCY: Frequency = Frequency::from_hz(250);

/// Calibrates the calling CPU's LAPIC timer and starts it as a periodic
/// 250 Hz interrupt on `TIMER_VECTOR`.
///
/// The first call, on the boot CPU, also masks the legacy PICs and maps and
/// enables the LAPIC. Later calls from other CPUs reuse that handle and only
/// set up their own timer.
///
/// # Safety
/// - Call once per CPU, at ring 0 with local interrupts disabled.
/// - The first call must be on the boot CPU, before any other CPU is started.
/// - Memory and `yaro_time` must be initialized, and `mapper` must give
///   exclusive access to the kernel page tables.
/// - The IDT must be loaded on this CPU before its interrupts are enabled,
///   since the timer is left running.
pub unsafe fn init(mapper: &mut PageMapper<X86Arch>) {
    assert!(LocalApic::is_supported(), "Local APIC is required");
    // SAFETY: Early boot has exclusive access to both legacy PICs. Mask all
    // their IRQs before enabling CPU interrupts; no PIC handlers are installed.
    unsafe {
        outb(0x21, 0xFF);
        outb(0xA1, 0xFF);
    }

    // SAFETY: Only the boot CPU's call runs this closure, and the caller
    // guarantees it has exclusive access to the page tables and its LAPIC.
    // Interrupts stay disabled until the initialized handle is published.
    LAPIC.call_once(|| unsafe { LocalApic::init(mapper) });
    let lapic = lapic();
    lapic.start_countdown(u32::MAX);
    let start_count = lapic.current_count();
    let start = Instant::now();

    while start.elapsed() < Duration::from_millis(10) {
        core::hint::spin_loop();
    }

    let ticks = start_count - lapic.current_count();
    let elapsed = start.elapsed();
    let numerator = u128::from(ticks) * 1_000_000_000;
    let denominator = elapsed.as_nanos() * u128::from(LAPIC_FREQUENCY.hz());
    let initial_count = u32::try_from((numerator + denominator / 2) / denominator)
        .expect("LAPIC initial count exceeds 32 bits");

    unsafe {
        lapic.start_timer(TIMER_VECTOR, initial_count);
    }
}

pub(crate) fn lapic() -> &'static LocalApic {
    LAPIC.get().expect("LAPIC not initialized")
}

pub(crate) fn eoi() {
    unsafe {
        lapic().eoi();
    }
}
