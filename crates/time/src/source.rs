use crate::Frequency;

/// Metadata describing a clock source in its supported execution environment.
#[derive(Debug)]
pub struct ClockSourceInfo {
    /// A human-readable name for diagnostics.
    pub name: &'static str,
    /// Counter ticks per second, valid on every CPU where the source is used.
    pub frequency: Frequency,
    /// A nonzero mask of contiguous low bits describing the counter width.
    ///
    /// For example, a 32-bit counter uses `u32::MAX as u64`, and a 64-bit
    /// counter uses `u64::MAX`. Computing elapsed ticks across wrapping requires
    /// sampling before a full counter period has elapsed.
    pub mask: u64,
}

/// A hardware counter that can be read from normal and interrupt context.
///
/// Implementations must not allocate, log, or wait on locks that interrupted
/// code could hold. `Sync` alone does not guarantee these properties.
///
/// Reads must return coherent samples of an advancing counter, modulo its
/// documented width, at the rate described by [`ClockSourceInfo::frequency`].
/// Implementations must document initialization requirements and which CPUs
/// support reading the source. Initially, use may be restricted to the boot CPU;
/// comparing samples across CPUs requires a shared counter epoch and rate.
pub trait ClockSource: Sync + Send {
    /// Returns raw counter ticks, not elapsed time or nanoseconds.
    ///
    /// Only the low bits selected by [`ClockSourceInfo::mask`] are significant.
    fn read_ticks(&self) -> u64;
}
