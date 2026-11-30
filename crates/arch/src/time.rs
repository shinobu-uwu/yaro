#[cfg(target_arch = "x86_64")]
pub use crate::x64::time::{calibrate, calibrate_from_frequency};
