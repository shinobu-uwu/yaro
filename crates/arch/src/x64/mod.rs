use core::mem;
use spin::Once;
use yaro_memory::address::{PhysicalAddress, VirtualAddress};

use crate::x64::{
    device::apic::{SPURIOUS_VECTOR_INDEX, TIMER_VECTOR},
    gdt::{GlobalDescriptorTable, SegmentSelector},
    idt::InterruptDescriptorTable,
    registers::InterruptStackFrame,
    tss::TaskStateSegment,
};

mod exceptions;

pub(crate) mod device;
pub(crate) mod gdt;
pub(crate) mod idt;
pub(crate) mod interrupts;
pub mod port;
pub(crate) mod registers;
pub mod smp;
pub(crate) mod syscall;
pub mod time;
pub(crate) mod tss;

const _: () = {
    assert!(mem::size_of::<VirtualAddress>() == 8);
    assert!(mem::size_of::<PhysicalAddress>() == 8);
    assert!(mem::size_of::<TablePointer>() == 10);
    assert!(mem::offset_of!(TablePointer, base) == 2);
};
const STACK_SIZE: usize = 16 * 1024; // 16KiB

// Slot 0 is null; the 64-bit TSS descriptor occupies slots 1 and 2.
pub(crate) const GDT_TSS: u16 = 1;
pub(crate) const GDT_KERNEL_CODE: u16 = 3;
pub(crate) const GDT_KERNEL_DATA: u16 = 4;
pub(crate) const GDT_USER_CODE: u16 = 5;
pub(crate) const GDT_USER_DATA: u16 = 6;

static IDT: Once<InterruptDescriptorTable> = Once::new();
static mut DOUBLE_FAULT_STACK: [u8; STACK_SIZE] = [0; STACK_SIZE];

#[derive(Debug, Clone)]
pub struct CpuState {
    pub tss: TaskStateSegment,
    pub gdt: GlobalDescriptorTable,
}

#[derive(Debug, Clone, Copy)]
#[repr(C, packed)]
pub struct TablePointer {
    pub(crate) limit: u16,
    pub(crate) base: VirtualAddress,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum PrivilegeLevel {
    Ring0 = 0,
    Ring1 = 1,
    Ring2 = 2,
    Ring3 = 3,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Selectors {
    pub(crate) kernel_code: SegmentSelector,
    pub(crate) kernel_data: SegmentSelector,
    pub(crate) user_code: SegmentSelector,
    pub(crate) user_data: SegmentSelector,
}

/// Installs the boot CPU's GDT, TSS, and exception handlers.
///
/// # Safety
/// Must be called exactly once, at ring 0 on the boot CPU, with interrupts
/// disabled and exclusive access to the GDT. No other CPU may use this GDT/TSS.
/// The GDT must remain mapped and writable, and the TSS must remain mapped,
/// for as long as they are active. The GDT must not be modified afterward.
/// The caller must arrange compatible segment selectors and interrupt handlers
/// before enabling interrupts, and configure TSS stacks before using them.
// Early boot provides exclusive access under the contract above. Also,
// for now the kenel is single-threaded, so no race condition can happen
// eventually this will be moved to a CPU-local structure
#[allow(static_mut_refs)]
pub unsafe fn init_global() {
    IDT.call_once(|| {
        let mut idt = InterruptDescriptorTable::empty();
        idt.divide_error.set_handler(exceptions::divide_error);
        idt.debug.set_handler(exceptions::debug);
        idt.nmi.set_handler(exceptions::nmi);
        idt.breakpoint.set_handler(exceptions::breakpoint);
        idt.overflow.set_handler(exceptions::overflow);
        idt.bound_range_exceeded
            .set_handler(exceptions::bound_range_exceeded);
        idt.invalid_opcode.set_handler(exceptions::invalid_opcode);
        idt.device_not_available
            .set_handler(exceptions::device_not_available);
        idt.x87_floating_point
            .set_handler(exceptions::x87_floating_point);
        idt.simd_floating_point
            .set_handler(exceptions::simd_floating_point);
        idt.virtualization.set_handler(exceptions::virtualization);
        idt.hv_injection_exception
            .set_handler(exceptions::hv_injection_exception);
        idt.invalid_tss.set_handler(exceptions::invalid_tss);
        idt.segment_not_present
            .set_handler(exceptions::segment_not_present);
        idt.stack_segment_fault
            .set_handler(exceptions::stack_segment_fault);
        idt.general_protection_fault
            .set_handler(exceptions::general_protection_fault);
        idt.page_fault.set_handler(exceptions::page_fault);
        idt.alignment_check.set_handler(exceptions::alignment_check);
        idt.cp_protection_exception
            .set_handler(exceptions::cp_protection_exception);
        idt.vmm_communication_exception
            .set_handler(exceptions::vmm_communication_exception);
        idt.security_exception
            .set_handler(exceptions::security_exception);
        idt.machine_check.set_handler(exceptions::machine_check);
        idt.double_fault
            .set_handler(exceptions::double_fault)
            .set_stack_index(Some(0));
        idt.interrupt_entry(SPURIOUS_VECTOR_INDEX)
            .set_handler(spurious_interrupt);
        idt.interrupt_entry(TIMER_VECTOR)
            .set_handler(timer_interrupt);

        idt
    });
}

impl PrivilegeLevel {
    #[inline]
    pub(crate) const fn from_u16(value: u16) -> Self {
        match value {
            0 => Self::Ring0,
            1 => Self::Ring1,
            2 => Self::Ring2,
            3 => Self::Ring3,
            _ => panic!("invalid privilege level"),
        }
    }
}

pub(crate) fn idt() -> &'static InterruptDescriptorTable {
    IDT.get().expect("IDT not initialized")
}

extern "x86-interrupt" fn spurious_interrupt(_frame: InterruptStackFrame) {}

extern "x86-interrupt" fn timer_interrupt(_frame: InterruptStackFrame) {
    device::timer_tick();
}
