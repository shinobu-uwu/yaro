use core::arch::x86_64::__cpuid;

use yaro_memory::{
    FRAME_ALLOCATOR,
    address::{PhysicalAddress, VirtualAddress},
    paging::{
        MappingFlags,
        arch::x64::{PageFlags, X86Arch},
        mapper::PageMapper,
    },
};

use crate::x64::registers::msr::{IA32_APIC_BASE, read_msr, write_msr};

pub(crate) const SPURIOUS_VECTOR_INDEX: u8 = 0xFF;
pub(crate) const TIMER_VECTOR: u8 = 0x40;
const DIVIDE_CONFIG_REG: u32 = 0x3E0;
const INITIAL_COUNT_REG: u32 = 0x380;
const CURRENT_COUNT_REG: u32 = 0x390;

#[derive(Debug)]
pub struct LocalApic {
    mode: LocalApicMode,
}

#[derive(Debug, PartialEq, Eq)]
enum LocalApicMode {
    X(VirtualAddress),
    X2,
}

impl LocalApic {
    pub fn is_supported() -> bool {
        let max_leaf = __cpuid(0x0).eax;

        if max_leaf < 1 {
            return false;
        }

        let features = __cpuid(1);
        features.edx & (1 << 9) != 0
    }

    /// # Safety
    /// This CPU must support LAPIC. Call at ring 0 with local interrupts
    /// disabled, memory initialized, and exclusive access to the page tables
    /// and this CPU's LAPIC. The architecture IDT must already be installed.
    pub(super) unsafe fn init(mapper: &mut PageMapper<X86Arch>) -> Self {
        let mut apic_base = unsafe { read_msr(IA32_APIC_BASE) };
        if apic_base & (1 << 11) == 0 {
            apic_base |= 1 << 11;
            // SAFETY: Early boot runs at ring 0 on this CPU. Preserve the base
            // and other control bits, enabling xAPIC before entering x2APIC.
            unsafe { write_msr(IA32_APIC_BASE, apic_base) };
        }

        let mode = if __cpuid(1).ecx & (1 << 21) != 0 {
            // SAFETY: CPUID reports x2APIC support and the APIC is enabled.
            unsafe { write_msr(IA32_APIC_BASE, apic_base | (1 << 10)) };
            LocalApicMode::X2
        } else {
            let physical_base = PhysicalAddress::from((apic_base & 0x000F_FFFF_FFFF_F000) as usize);
            let virtual_base = physical_base.to_hhdm();
            // SAFETY: This is the xAPIC MMIO page and the caller has exclusive
            // access to the active page tables.
            unsafe {
                mapper
                    .map_to(
                        physical_base,
                        virtual_base,
                        PageFlags::new().write(true) | PageFlags::NO_CACHE,
                        &mut *FRAME_ALLOCATOR.lock(),
                    )
                    .expect("Failed to map xAPIC page")
                    .flush();
            }
            LocalApicMode::X(virtual_base)
        };

        let lapic = Self { mode };
        // Software-enable LAPIC and select spurious vector 255.
        unsafe {
            // Mask local sources without handlers, including legacy PIC delivery
            // through LINT0. The timer is unmasked separately when started.
            lapic.write(0x320, 1 << 16);
            lapic.write(0x350, 1 << 16);
            lapic.write(0x360, 1 << 16);
            lapic.write(0x370, 1 << 16);
            lapic.write(0x80, 0); // Accept all interrupt priority classes.
            lapic.write(0xF0, 0x100 | SPURIOUS_VECTOR_INDEX as u32);
        }

        lapic
    }

    /// Starts a periodic countdown in uncalibrated APIC timer ticks.
    ///
    /// # Safety
    /// This CPU's LAPIC must be initialized, local interrupts disabled, and
    /// `vector` installed in the IDT with a handler that sends EOI. The caller
    /// must have exclusive access to this CPU's timer registers.
    pub unsafe fn start_timer(&self, vector: u8, initial_count: u32) {
        assert!(vector >= 32 && vector != SPURIOUS_VECTOR_INDEX);
        assert!(initial_count > 0);

        // SAFETY: The caller guarantees initialized hardware and exclusive
        // access. Configure while masked and start by writing the count last.
        unsafe {
            self.write(0x320, (1 << 16) | u32::from(vector));
            self.write(0x380, 0);
            self.write(0x3E0, 0b1011); // Divide by 1.
            self.write(0x320, (1 << 17) | u32::from(vector)); // Periodic.
            self.write(0x380, initial_count);
        }
    }

    pub fn start_countdown(&self, initial_count: u32) {
        assert!(initial_count > 0);
        unsafe {
            self.write(0x320, (1 << 16) | u32::from(TIMER_VECTOR));
            self.set_divide(0b1011);
            self.write(INITIAL_COUNT_REG, initial_count);
        }
    }

    #[inline]
    pub fn current_count(&self) -> u32 {
        unsafe { self.read(CURRENT_COUNT_REG) }
    }

    /// Acknowledges the current interrupt on this CPU.
    ///
    /// # Safety
    /// The APIC must be initialized, and an interrupt requiring EOI
    /// must have been serviced on this CPU.
    #[inline]
    pub unsafe fn eoi(&self) {
        unsafe {
            self.write(0xB0, 0);
        }
    }

    #[inline]
    pub unsafe fn set_divide(&self, value: u32) {
        unsafe { self.write(DIVIDE_CONFIG_REG, value) }
    }

    unsafe fn write(&self, reg: u32, value: u32) {
        match self.mode {
            LocalApicMode::X(base) => unsafe {
                core::ptr::write_volatile((base + reg).as_mut_ptr(), value);
            },
            LocalApicMode::X2 => {
                let msr = 0x800 + (reg >> 4);
                unsafe {
                    write_msr(msr, value as _);
                }
            }
        }
    }

    unsafe fn read(&self, reg: u32) -> u32 {
        match self.mode {
            LocalApicMode::X(base) => unsafe {
                core::ptr::read_volatile((base + reg).as_ptr::<u32>())
            },
            LocalApicMode::X2 => {
                let msr = 0x800 + (reg >> 4);
                unsafe { read_msr(msr) as _ }
            }
        }
    }
}
