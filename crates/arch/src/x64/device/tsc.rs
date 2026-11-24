use core::arch::{
    asm,
    x86_64::{__cpuid, __rdtscp},
};

use yaro_log::debug;
use yaro_time::source::ClockSource;

pub struct Tsc {
    rdtscp_supported: bool,
}

impl Tsc {
    pub fn new() -> Self {
        let max_extended_leaf = __cpuid(0x8000_0000).eax;

        let rdtscp_supported = if max_extended_leaf < 0x8000_0001 {
            false
        } else {
            __cpuid(0x8000_0001).edx & (1 << 27) != 0
        };

        debug!("rdtscp supported: {rdtscp_supported}");

        Self { rdtscp_supported }
    }

    pub fn read_ordered(&self) -> u64 {
        if self.rdtscp_supported {
            let mut aux = 0;
            unsafe { __rdtscp(&mut aux) }
        } else {
            let low: u32;
            let high: u32;
            unsafe {
                asm!("lfence", "rdtsc", out("rax") low, out("rdx") high, options(nostack, preserves_flags));
            };

            (u64::from(high) << 32) | u64::from(low)
        }
    }
}

impl ClockSource for Tsc {
    fn read_ticks(&self) -> u64 {
        self.read_ordered()
    }
}
