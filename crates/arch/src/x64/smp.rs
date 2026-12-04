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

pub fn init_cpu<T>(per_cpu: &'static mut PerCpu<T>) {
    let base = addr_of!(DOUBLE_FAULT_STACK) as usize;
    let top = VirtualAddress::new(base + STACK_SIZE);
    per_cpu.tss.ist[0] = top;

    let tss_selector = per_cpu.gdt.push_back(Descriptor::tss(&per_cpu.tss));
    let kernel_code = per_cpu.gdt.push_back(Descriptor::kernel_code());
    let kernel_data = per_cpu.gdt.push_back(Descriptor::kernel_data());
    let user_code = per_cpu.gdt.push_back(Descriptor::user_code());
    let user_data = per_cpu.gdt.push_back(Descriptor::user_data());

    let per_cpu: &'static PerCpu<T> = per_cpu;
    per_cpu
        .self_ptr
        .store(ptr::from_ref(per_cpu).cast_mut(), Ordering::Relaxed);

    unsafe {
        per_cpu.gdt.load();
        idt().load();

        // SAFETY: These selectors refer to the present ring-0 code and data
        // descriptors just installed. The caller guarantees a valid stack and
        // disabled interrupts. The far return reloads CS without changing RSP
        // overall; the remaining moves reload the stack and data selectors.
        core::arch::asm!(
            "push {code}",
            "lea rax, [rip + 2f]",
            "push rax",
            "retfq",
            "2:",
            "mov ss, {data:x}",
            "mov ds, {data:x}",
            "mov es, {data:x}",
            // zero GS and FS
            "xor rax, rax",
            "mov fs, rax",
            "mov gs, rax",
            code = in(reg) u64::from(kernel_code.as_u16()),
            data = in(reg) kernel_data.as_u16(),
            out("rax") _,
            options(preserves_flags),
        );

        TaskStateSegment::load(tss_selector);

        let addr = ptr::from_ref(per_cpu) as u64;
        let low = addr & 0xFFFF_FFFF;
        let high = addr >> 32;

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

        syscall::init(Selectors {
            kernel_code,
            kernel_data,
            user_code,
            user_data,
        });
    }
}

pub fn current<T>() -> &'static PerCpu<T> {
    let ptr: *const PerCpu<T>;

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
