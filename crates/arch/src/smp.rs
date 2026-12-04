#[cfg(target_arch = "x86_64")]
pub use crate::x64::smp::{PerCpu, current, init_cpu};
