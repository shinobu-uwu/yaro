use core::fmt;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Frequency(u64);

impl fmt::Debug for Frequency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:.3}MHz", self.mhz_f64())
    }
}

impl Frequency {
    /// Returns `None` if `hz` is zero.
    #[inline]
    pub const fn from_hz(hz: u64) -> Self {
        Self(hz)
    }

    /// Returns `None` if `khz` is zero or its value in hertz overflows `u64`.
    #[inline]
    pub const fn from_khz(khz: u64) -> Self {
        let hz = khz
            .checked_mul(1000)
            .expect("Frequency::from_khz overflowed");
        Self::from_hz(hz)
    }

    /// Returns `None` if `mhz` is zero or its value in hertz overflows `u64`.
    #[inline]
    pub const fn from_mhz(mhz: u64) -> Self {
        let hz = mhz
            .checked_mul(1000 * 1000)
            .expect("Frequency::from_mhz overflowed");
        Self::from_hz(hz)
    }

    /// Returns `None` if `ghz` is zero or its value in hertz overflows `u64`.
    #[inline]
    pub const fn from_ghz(ghz: u64) -> Self {
        let hz = ghz
            .checked_mul(1000 * 1000 * 1000)
            .expect("Frequency::from_ghz overflowed");
        Self::from_hz(hz)
    }

    /// Returns the exact frequency in hertz.
    #[inline]
    pub const fn hz(&self) -> u64 {
        self.0
    }

    /// Returns whole kilohertz, rounding down. This can return zero.
    #[inline]
    pub const fn khz(&self) -> u64 {
        self.hz() / 1000
    }

    /// Returns whole megahertz, rounding down. This can return zero.
    #[inline]
    pub const fn mhz(&self) -> u64 {
        self.hz() / (1000 * 1000)
    }

    /// Returns whole gigahertz, rounding down. This can return zero.
    #[inline]
    pub const fn ghz(&self) -> u64 {
        self.hz() / (1000 * 1000 * 1000)
    }

    /// Returns the exact frequency in hertz.
    #[inline]
    pub const fn hz_f64(&self) -> f64 {
        self.0 as f64
    }

    /// Returns whole kilohertz, rounding down. This can return zero.
    #[inline]
    pub const fn khz_f64(&self) -> f64 {
        self.hz() as f64 / 1000.0
    }

    /// Returns whole megahertz, rounding down. This can return zero.
    #[inline]
    pub const fn mhz_f64(&self) -> f64 {
        self.hz() as f64 / (1000 * 1000) as f64
    }

    /// Returns whole gigahertz, rounding down. This can return zero.
    #[inline]
    pub const fn ghz_f64(&self) -> f64 {
        self.hz() as f64 / (1000 * 1000 * 1000) as f64
    }
}
