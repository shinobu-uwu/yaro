#![no_std]
#![feature(abi_x86_interrupt)]

pub mod device;
pub mod interrupts;
pub mod time;
#[cfg(target_arch = "x86_64")]
pub mod x64;
#[cfg(target_arch = "x86_64")]
pub use x64::init_global;
pub mod smp;
