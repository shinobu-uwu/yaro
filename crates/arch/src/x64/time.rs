use yaro_log::debug;
use yaro_time::{
    Frequency,
    source::{ClockSource, ClockSourceInfo},
};

use crate::x64::device::{
    pit::{self, PIT_FREQUENCY, Pit},
    tsc::Tsc,
};

pub fn calibrate_from_frequency(frequency: Frequency) -> (ClockSourceInfo, impl ClockSource) {
    (
        ClockSourceInfo {
            name: "tsc",
            frequency,
            mask: u64::MAX,
        },
        Tsc::new(),
    )
}

pub fn calibrate() -> (ClockSourceInfo, impl ClockSource) {
    let tsc = Tsc::new();
    let mut pit = Pit::new();
    // roughly 10ms
    let count = 11_932u16;
    let [low, high] = count.to_le_bytes();

    unsafe {
        pit.write_command(0b10110000);
        pit.write(pit::Channel::Channel2, low);
        pit.write(pit::Channel::Channel2, high);
    }

    let start = tsc.read_ordered();

    while unsafe { !pit.channel_2_output_high() } {
        core::hint::spin_loop();
    }

    let end = tsc.read_ordered();
    let ticks = end.wrapping_sub(start);
    debug!("TSC start: {start}");
    debug!("TSC end: {end}");
    debug!("TSC ticsk: {ticks}");
    // the first multiplication is almost guaranteed to overflow with a u64,
    // so we use a u128 and later cast the frequency back to u64
    let hz = u128::from(ticks) * u128::from(PIT_FREQUENCY.hz()) / u128::from(count);
    let hz = u64::try_from(hz).expect("TSC frequency overflowed");
    let frequency = Frequency::from_hz(hz);
    debug!("TSC frequency: {:#?}", frequency);

    (
        ClockSourceInfo {
            name: "tsc",
            frequency,
            mask: u64::MAX,
        },
        tsc,
    )
}
