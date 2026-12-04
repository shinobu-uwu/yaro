#![no_std]

extern crate alloc;

use alloc::boxed::Box;
use core::fmt;
use yaro_arch::smp::{PerCpu, init_cpu};

static mut BSP: CpuLocal = CpuLocal::new(CpuData { id: CpuId(0) });

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CpuId(u32);

#[derive(Debug)]
pub struct CpuData {
    pub id: CpuId,
}

pub type CpuLocal = PerCpu<CpuData>;

impl CpuId {
    pub fn new(id: u32) -> Self {
        Self(id)
    }
}

impl fmt::Display for CpuId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Initializes the boot CPU's per-CPU block and makes it the current one.
///
/// # Safety
/// - Must be called exactly once, on the boot CPU. A second call would create
///   a second `&'static mut` to `BSP` and append to a GDT the CPU is already
///   using.
/// - Must run at ring 0 with interrupts disabled, since the GDT, segment
///   registers, TSS and GS base are replaced while it runs.
/// - The global IDT must already be installed (`yaro_arch::init_global`), so
///   exceptions taken afterwards find their handlers and the IST entry.
/// - Nothing else may read or write `BSP` before or during the call. Afterwards
///   it may only be reached through the current CPU's per-CPU pointer.
#[allow(static_mut_refs)]
pub unsafe fn init_bsp(id: CpuId) {
    // SAFETY: The caller guarantees this is the only call and that nothing else
    // references `BSP`, so the write to `data.id` and the `&'static mut` handed
    // to `init_cpu` are exclusive. `BSP` is a static, so its address is stable
    // for the lifetime the GDT, TSS and GS base require. The remaining
    // `init_cpu` requirements (ring 0, interrupts disabled, IDT installed) are
    // forwarded from this function's own contract, and this crate always
    // instantiates `PerCpu` with `CpuData`.
    unsafe {
        BSP.data.id = id;
        init_cpu(&mut BSP);
    }
}

/// Allocates a per-CPU block for the calling CPU and makes it the current one.
/// The block is leaked: it lives for as long as the CPU does.
///
/// # Safety
/// - Must be called exactly once on each application processor, by that
///   processor, and never on the boot CPU (use [`init_bsp`] there).
/// - Must run at ring 0 with interrupts disabled, since the GDT, segment
///   registers, TSS and GS base are replaced while it runs.
/// - The global IDT must already be installed (`yaro_arch::init_global`) and
///   the kernel heap must be initialized.
pub unsafe fn init_current(id: CpuId) {
    let cpu_local = Box::leak(Box::new(CpuLocal::new(CpuData { id })));
    // SAFETY: The block is freshly built and leaked, so it is exclusive,
    // `'static` and at a stable address. The caller guarantees ring 0,
    // disabled interrupts, an installed IDT and a single call on this CPU.
    // This crate always instantiates `PerCpu` with `CpuData`.
    unsafe { init_cpu(cpu_local) };
}

/// Returns the calling CPU's per-CPU block.
///
/// # Safety
/// - [`init_bsp`] or [`init_current`] must have completed on the calling CPU.
/// - The reference describes the CPU the caller was running on at the time of
///   the call. Once tasks can migrate, the caller must prevent migration for
///   as long as it relies on that.
pub unsafe fn current() -> &'static CpuLocal {
    // SAFETY: The caller guarantees this CPU was initialized through this
    // crate, which always uses `T = CpuData`.
    unsafe { yaro_arch::smp::current() }
}
