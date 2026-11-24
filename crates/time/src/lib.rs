#![no_std]

extern crate alloc;

mod frequency;
pub mod instant;
pub mod source;

use core::time::Duration;

use alloc::boxed::Box;
pub use frequency::Frequency;
pub use instant::Instant;
use spin::Once;

use crate::source::{ClockSource, ClockSourceInfo};

static CLOCK_SOURCE: Once<RegisteredClockSource> = Once::new();
static BOOT_TIME: Once<Duration> = Once::new();

struct RegisteredClockSource {
    info: ClockSourceInfo,
    source: Box<dyn ClockSource>,
}

/// Installs the first clock source after the kernel heap is available.
pub fn init(info: ClockSourceInfo, source: impl ClockSource + 'static, boot_time: Duration) {
    CLOCK_SOURCE.call_once(|| RegisteredClockSource {
        info,
        source: Box::new(source),
    });
    BOOT_TIME.call_once(|| boot_time);
}

fn registered_clock() -> &'static RegisteredClockSource {
    CLOCK_SOURCE.get().expect("Clock source not initialized")
}

fn boot_time() -> Duration {
    *BOOT_TIME.get().expect("Startup not initialized")
}
