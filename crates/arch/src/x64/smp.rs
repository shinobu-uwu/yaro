use core::{
    arch::asm,
    mem::offset_of,
    ptr::{self, addr_of},
    sync::atomic::{AtomicPtr, AtomicU64, Ordering},
};

use yaro_memory::address::VirtualAddress;

use crate::x64::{
    DOUBLE_FAULT_STACK, IDT, STACK_SIZE, Selectors,
    gdt::{Descriptor, GlobalDescriptorTable},
    idt,
    registers::msr::{IA32_GS_BASE, IA32_KERNEL_GS_BASE},
    syscall,
    tss::TaskStateSegment,
};

#[repr(C)]
#[derive(Debug)]
pub struct PerCpu<T> {
    // self reference for quick access via gs:[0]
    self_ptr: AtomicPtr<PerCpu<T>>,
    user_rsp: AtomicU64,   // gs:[8]
    kernel_rsp: AtomicU64, // gs:[16]
    tss: TaskStateSegment,
    gdt: GlobalDescriptorTable,
    pub data: T,
}

impl<T> PerCpu<T> {
    pub const fn new(data: T) -> Self {
        Self {
            self_ptr: AtomicPtr::new(ptr::null_mut()),
            user_rsp: AtomicU64::new(0),
            kernel_rsp: AtomicU64::new(0),
            tss: TaskStateSegment::new(),
            gdt: GlobalDescriptorTable::new(),
            data,
        }
    }
}

/// Installs `per_cpu` as the calling CPU's per-CPU block: fills in and loads
/// its GDT and TSS, loads the shared IDT, reloads the segment registers and
/// points `GS_BASE` at the block.
///
/// # Safety
/// - Must execute at ring 0 with interrupts disabled, on a valid kernel stack.
/// - Must be called at most once per CPU and once per block; `per_cpu` must be
///   freshly built with [`PerCpu::new`], so its GDT holds only the null entry.
/// - [`init_global`](crate::x64::init_global) must have run, so the shared IDT
///   exists.
/// - Every CPU must use the same `T`, since [`current`] trusts its caller's `T`.
/// - The block must stay mapped at this address for as long as the CPU runs.
pub unsafe fn init_cpu<T>(per_cpu: &'static mut PerCpu<T>) {
    let base = addr_of!(DOUBLE_FAULT_STACK) as usize;
    let top = VirtualAddress::new(base + STACK_SIZE);
    per_cpu.tss.ist[0] = top;

    let tss_selector = per_cpu.gdt.push_back(Descriptor::tss(&per_cpu.tss));
    let kernel_code = per_cpu.gdt.push_back(Descriptor::kernel_code());
    let kernel_data = per_cpu.gdt.push_back(Descriptor::kernel_data());
    let user_code = per_cpu.gdt.push_back(Descriptor::user_code());
    let user_data = per_cpu.gdt.push_back(Descriptor::user_data());

    // Exclusive access ends here: once the address is published through
    // `self_ptr` and GS, the block is only ever reached by shared reference.
    let per_cpu: &'static PerCpu<T> = per_cpu;
    per_cpu
        .self_ptr
        .store(ptr::from_ref(per_cpu).cast_mut(), Ordering::Relaxed);

    // SAFETY: The GDT lives in a `'static` block that is never modified again,
    // and the caller guarantees ring 0 with interrupts disabled. The segment
    // registers still cache descriptors from the previous GDT until the reload
    // below, so execution continues safely across the switch.
    unsafe { per_cpu.gdt.load() };

    // SAFETY: These selectors refer to the present ring-0 code and data
    // descriptors just installed. The caller guarantees a valid stack and
    // disabled interrupts. The far return reloads CS without changing RSP
    // overall; the remaining moves reload the stack and data selectors. FS and
    // GS get the null selector, which is valid in long mode; their bases are
    // not in use yet, so clearing them loses nothing.
    unsafe {
        core::arch::asm!(
            "push {code}",
            "lea rax, [rip + 2f]",
            "push rax",
            "retfq",
            "2:",
            "mov ss, {data:x}",
            "mov ds, {data:x}",
            "mov es, {data:x}",
            code = in(reg) u64::from(kernel_code.as_u16()),
            data = in(reg) kernel_data.as_u16(),
            out("rax") _,
            options(preserves_flags),
        );
    }

    // SAFETY: `tss_selector` names the available TSS descriptor pushed above in
    // the GDT that is now loaded. The TSS is part of the same `'static` block,
    // and the GDT is writable so the CPU can mark the descriptor busy.
    unsafe { TaskStateSegment::load(tss_selector) };

    // SAFETY: The shared IDT is immutable after `init_global` and lives in a
    // static. Its handlers use the kernel code selector, which has the same
    // index in every per-CPU GDT, and its only IST entry was set in this
    // CPU's TSS above.
    unsafe { idt().load() };

    let addr = ptr::from_ref(per_cpu) as u64;
    let low = addr & 0xFFFF_FFFF;
    let high = addr >> 32;

    // SAFETY: Ring 0, and both MSRs exist on every x86-64 CPU. `addr` is the
    // canonical address of a `'static` block. This runs after the GS selector
    // load above, which may reset the base. In kernel mode `GS_BASE` holds the
    // per-CPU pointer and `KERNEL_GS_BASE` holds the (not yet used) user value.
    unsafe {
        asm!(
            "wrmsr",
            in("rcx") IA32_GS_BASE,
            in("rax") low,
            in("rdx") high,
        );

        asm!(
            "wrmsr",
            in("rcx") IA32_KERNEL_GS_BASE,
            in("rax") 0,
            in("rdx") 0,
        );
    }

    syscall::init(Selectors {
        kernel_code,
        kernel_data,
        user_code,
        user_data,
    });
}

/// Returns the calling CPU's per-CPU block.
///
/// # Safety
/// - [`init_cpu`] must have completed on the calling CPU, with this same `T`.
///   Before that, `GS_BASE` is null or stale and this reads arbitrary memory.
/// - The reference describes the CPU the caller was running on at the time of
///   the call. Once tasks can migrate, the caller must prevent migration for
///   as long as it relies on that.
pub unsafe fn current<T>() -> &'static PerCpu<T> {
    let ptr: *const PerCpu<T>;

    // SAFETY: The caller guarantees `init_cpu::<T>` ran on this CPU, so
    // `GS_BASE` points at a live `PerCpu<T>` whose `self_ptr` field holds the
    // block's own address. That field sits before `data` in a `repr(C)`
    // struct, so its offset is the same for every `T`. The block is `'static`
    // and only shared references to it exist after `init_cpu`.
    unsafe {
        asm!(
            "mov {}, gs:[{offset}]",
            out(reg) ptr,
            offset = const offset_of!(PerCpu<()>, self_ptr),
            options(nostack, readonly, preserves_flags),
        );
        &*ptr
    }
}
