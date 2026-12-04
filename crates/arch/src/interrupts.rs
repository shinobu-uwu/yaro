use spin::Once;

#[cfg(target_arch = "x86_64")]
pub use crate::x64::interrupts::*;

static TIMER_HANDLER: Once<fn() -> TickAction> = Once::new();

pub enum TickAction {
    TaskSwitch,
    NoOp,
}

pub fn set_timer_handler(f: fn() -> TickAction) {
    TIMER_HANDLER.call_once(|| f);
}

pub(crate) fn timer_handler() -> &'static fn() -> TickAction {
    TIMER_HANDLER.get().expect("Timer handler not initialized")
}
