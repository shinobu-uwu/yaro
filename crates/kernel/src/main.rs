#![no_std]
#![no_main]

mod allocator;
mod sink;
extern crate alloc;
use core::arch::asm;
use core::time::Duration;

use limine::memmap;
use limine::mp::MpInfo;
use limine::request::{
    DateAtBootRequest, HhdmRequest, MemmapRequest, MpRequest, TscFrequencyRequest,
};
use limine::{BaseRevision, RequestsEndMarker, RequestsStartMarker};
use yaro_arch::interrupts::{self, set_timer_handler};
use yaro_log::{error, info};
use yaro_memory::memory_map::{MemoryRegion, MemoryType};
use yaro_memory::page_mapper;
use yaro_smp::CpuId;
use yaro_time::Frequency;

use crate::sink::framebuffer::FRAMEBUFFER;

// Keep the bootloader-visible records between the linker script's request markers.
#[used]
#[unsafe(link_section = ".requests")]
static BASE_REVISION: BaseRevision = BaseRevision::with_revision(6);

#[used]
#[unsafe(link_section = ".requests")]
static TSC_FREQUENCY_REQUEST: TscFrequencyRequest = TscFrequencyRequest::new();

#[used]
#[unsafe(link_section = ".requests")]
static HHDM_REQUEST: HhdmRequest = HhdmRequest::new();

#[used]
#[unsafe(link_section = ".requests")]
static MEMORY_MAP_REQUEST: MemmapRequest = MemmapRequest::new();

#[used]
#[unsafe(link_section = ".requests")]
static BOOT_TIME_REQUEST: DateAtBootRequest = DateAtBootRequest::new();

#[used]
#[unsafe(link_section = ".requests")]
static MP_REQUEST: MpRequest = MpRequest::new(0);

#[used]
#[unsafe(link_section = ".requests_start_marker")]
static _START_MARKER: RequestsStartMarker = RequestsStartMarker::new();

#[used]
#[unsafe(link_section = ".requests_end_marker")]
static _END_MARKER: RequestsEndMarker = RequestsEndMarker::new();

#[unsafe(no_mangle)]
unsafe extern "C" fn kmain() -> ! {
    assert!(
        BASE_REVISION.is_supported(),
        "Limine base revision 6 required"
    );
    let hhdm_offset = HHDM_REQUEST.response().expect("HHDM request failed").offset as usize;
    let memory_map = MEMORY_MAP_REQUEST
        .response()
        .expect("Memory Map request failed")
        .entries();
    let regions = memory_map.iter().map(|entry| MemoryRegion {
        base: entry.base.into(),
        len: entry.length as usize,
        memory_type: convert_memory_type(entry.type_),
    });
    let timestamp = BOOT_TIME_REQUEST
        .response()
        .expect("Boot Time request failed")
        .timestamp;
    let tsc_freq = TSC_FREQUENCY_REQUEST
        .response()
        .map(|r| Frequency::from_hz(r.frequency));

    // The time crate represents boot time as a duration since the Unix epoch.
    let boot_time = Duration::from_secs(u64::try_from(timestamp).unwrap_or(0));

    yaro_log::init().expect("Failed to init logging");
    yaro_log::register_sink(&sink::serial::Serial).expect("Sink buffer is full");

    // SAFETY: This is the boot CPU's only initialization call. Limine enters
    // with interrupts disabled; no secondary CPUs have been started.
    yaro_arch::init_global();

    yaro_memory::init(hhdm_offset, regions);
    allocator::init();

    match tsc_freq {
        Some(frequency) => {
            let (info, source) = yaro_arch::time::calibrate_from_frequency(frequency);
            yaro_time::init(info, source, boot_time);
        }
        None => {
            let (info, source) = yaro_arch::time::calibrate();
            yaro_time::init(info, source, boot_time);
        }
    }

    let mp = MP_REQUEST.response().expect("MP request failed");

    for c in mp.cpus() {
        if c.lapic_id == mp.bsp_lapic_id {
            // SAFETY: This is the boot CPU and the only call. Limine entered
            // with interrupts disabled and they were never enabled; the IDT
            // was installed by `init_global`, and nothing else touches the
            // BSP block.
            unsafe { yaro_smp::init_bsp(CpuId::new(c.processor_id)) };
            unsafe { yaro_arch::device::init(&mut page_mapper()) };
            set_timer_handler(|| {
                let cpu = unsafe { yaro_smp::current() };
                info!("Tick from CPU {}", cpu.data.id);
                interrupts::TickAction::NoOp
            });
            interrupts::enable();
            continue;
        }

        c.bootstrap(bootstrap, 0);
    }

    // SAFETY: Early CPU setup installed the IDT; memory is initialized, local
    // interrupts remain disabled, and no secondary CPUs have been started.

    hcf();
}

unsafe extern "C" fn bootstrap(info: &MpInfo) -> ! {
    // SAFETY: Limine starts each AP at ring 0 with interrupts disabled, and
    // this is the only call on this CPU. The BSP installed the global IDT and
    // initialized the heap before starting any AP.
    unsafe { yaro_smp::init_current(CpuId::new(info.processor_id)) };
    // SAFETY: This CPU's IDT was loaded by `init_current`; memory is
    // initialized and local interrupts remain disabled. The page mapper guard
    // gives exclusive access to the kernel page tables.
    unsafe {
        yaro_arch::device::init(&mut page_mapper());
    };

    interrupts::enable();

    hcf();
}

fn convert_memory_type(entry_type: u64) -> MemoryType {
    match entry_type {
        memmap::MEMMAP_USABLE => MemoryType::Usable,
        memmap::MEMMAP_RESERVED | memmap::MEMMAP_MAPPED_RESERVED => MemoryType::Reserved,
        memmap::MEMMAP_ACPI_RECLAIMABLE => MemoryType::AcpiReclaimable,
        memmap::MEMMAP_ACPI_NVS => MemoryType::AcpiNvs,
        memmap::MEMMAP_BAD_MEMORY => MemoryType::Bad,
        memmap::MEMMAP_BOOTLOADER_RECLAIMABLE => MemoryType::BootloaderReclaimable,
        memmap::MEMMAP_EXECUTABLE_AND_MODULES => MemoryType::Executable,
        memmap::MEMMAP_FRAMEBUFFER => MemoryType::FrameBuffer,
        // Unknown types must never be treated as usable memory.
        _ => MemoryType::Reserved,
    }
}

#[panic_handler]
fn rust_panic(info: &core::panic::PanicInfo) -> ! {
    interrupts::disable();
    error!("Kernel panic\n{info}");
    hcf();
}
fn hcf() -> ! {
    loop {
        halt_once();
    }
}

fn halt_once() {
    // SAFETY: Executed at kernel privilege with a valid stack. In the normal
    // idle loop interrupts are enabled and the timer wakes this CPU.
    unsafe {
        #[cfg(target_arch = "x86_64")]
        asm!("hlt");
        #[cfg(any(target_arch = "aarch64", target_arch = "riscv64"))]
        asm!("wfi");
        #[cfg(target_arch = "loongarch64")]
        asm!("idle 0");
    }
}
