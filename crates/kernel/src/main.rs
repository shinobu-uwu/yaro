#![no_std]
#![no_main]

mod allocator;
mod sink;

extern crate alloc;

use core::arch::asm;

use limine::BaseRevision;
use limine::memory_map::EntryType;
use limine::request::{
    DateAtBootRequest, HhdmRequest, MemoryMapRequest, RequestsEndMarker, RequestsStartMarker,
};
use yaro_arch::interrupts;
use yaro_log::{error, info, warn};
use yaro_memory::memory_map::{MemoryRegion, MemoryType};
use yaro_memory::paging::CurrentArch;
use yaro_memory::paging::mapper::PageMapper;
use yaro_time::Instant;

/// Sets the base revision to the latest revision supported by the crate.
/// See specification for further info.
/// Be sure to mark all limine requests with #[used], otherwise they may be removed by the compiler.
#[used]
// The .requests section allows limine to find the requests faster and more safely.
#[unsafe(link_section = ".requests")]
static BASE_REVISION: BaseRevision = BaseRevision::new();

#[unsafe(link_section = ".requests")]
static HHDM_REQUEST: HhdmRequest = HhdmRequest::new();

#[unsafe(link_section = ".requests")]
static MEMORY_MAP_REQUEST: MemoryMapRequest = MemoryMapRequest::new();

#[unsafe(link_section = ".requests")]
static BOOT_TIME_REQUEST: DateAtBootRequest = DateAtBootRequest::new();

/// Define the stand and end markers for Limine requests.
#[used]
#[unsafe(link_section = ".requests_start_marker")]
static _START_MARKER: RequestsStartMarker = RequestsStartMarker::new();
#[used]
#[unsafe(link_section = ".requests_end_marker")]
static _END_MARKER: RequestsEndMarker = RequestsEndMarker::new();

#[unsafe(no_mangle)]
unsafe extern "C" fn kmain() -> ! {
    // All limine requests must also be referenced in a called function, otherwise they may be
    // removed by the linker.
    assert!(BASE_REVISION.is_supported());
    yaro_log::init().expect("Failed to init logging");
    yaro_log::register_sink(&sink::serial::Serial).expect("Sink buffer is full");
    // SAFETY: Limine's mappings remain active and this sink is the only owner
    // of the framebuffer. Initialization precedes interrupts and other CPUs.
    match unsafe { sink::framebuffer::init() } {
        Ok(()) => {
            yaro_log::register_sink(&sink::framebuffer::FRAMEBUFFER).expect("Sink buffer is full");
        }
        Err(reason) => warn!("Framebuffer logging unavailable: {reason}"),
    }
    // SAFETY: This is the boot CPU's only initialization call. Limine enters
    // with interrupts disabled; no secondary CPUs have been started.
    unsafe {
        yaro_arch::init();
    }

    let hhdm_offset = HHDM_REQUEST
        .get_response()
        .map(|r| r.offset() as usize)
        .expect("HHDM request failed");
    let memory_map = MEMORY_MAP_REQUEST
        .get_response()
        .map(|r| r.entries())
        .expect("Memory Map request failed");
    let regions = memory_map.iter().map(|entry| MemoryRegion {
        base: entry.base.into(),
        len: entry.length as usize,
        memory_type: convert_memory_type(entry.entry_type),
    });
    let boot_time = BOOT_TIME_REQUEST
        .get_response()
        .expect("Boot Time request failed");

    yaro_memory::init(hhdm_offset, regions);
    allocator::init();

    let mut mapper: PageMapper<CurrentArch> = PageMapper::new();

    // SAFETY: Early CPU setup installed the IDT; memory is initialized, local
    // interrupts remain disabled, and no secondary CPUs have been started.
    unsafe { yaro_arch::device::init(&mut mapper) };
    // interrupts::enable();
    let (info, source) = yaro_arch::time::calibrate();
    yaro_time::init(info, source, boot_time.timestamp());

    let now = Instant::now();

    for _ in 0..10_000usize {
        core::hint::spin_loop();
    }

    info!("{:#?}", now.elapsed());

    hcf();
}

fn convert_memory_type(entry_type: EntryType) -> MemoryType {
    match entry_type {
        EntryType::USABLE => MemoryType::Usable,
        EntryType::RESERVED => MemoryType::Reserved,
        EntryType::ACPI_RECLAIMABLE => MemoryType::AcpiReclaimable,
        EntryType::ACPI_NVS => MemoryType::AcpiNvs,
        EntryType::BAD_MEMORY => MemoryType::Bad,
        EntryType::BOOTLOADER_RECLAIMABLE => MemoryType::BootloaderReclaimable,
        EntryType::EXECUTABLE_AND_MODULES => MemoryType::Executable,
        EntryType::FRAMEBUFFER => MemoryType::FrameBuffer,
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
