use yaro_time::Frequency;

use crate::x64::port::{inb, outb};

const PIT_PORT: u16 = 0x40;
const COMMAND_PORT: u16 = 0x43;
const SYSTEM_CONTROL_PORT_B: u16 = 0x61;
const CHANNEL_2_OUTPUT: u8 = 1 << 5;
pub const PIT_FREQUENCY: Frequency = Frequency::from_hz(1193182);

pub struct Pit(u16);

#[derive(Debug, Clone, Copy)]
#[repr(u8)]
pub enum Channel {
    Channel0,
    Channel1,
    Channel2,
}

impl Pit {
    pub const fn new() -> Self {
        Self(PIT_PORT)
    }

    /// Samples channel 2's OUT pin. In mode 0 it goes high at terminal count.
    ///
    /// # Safety
    /// The caller must have permission to read system control port B.
    pub unsafe fn channel_2_output_high(&self) -> bool {
        (unsafe { inb(SYSTEM_CONTROL_PORT_B) } & CHANNEL_2_OUTPUT) != 0
    }

    /// Reads the next byte in the channel's programmed access sequence.
    ///
    /// # Safety
    /// The caller must have port I/O permission and coordinate access to the
    /// channel, including interrupt handlers, from latch through final read.
    pub unsafe fn read(&mut self, channel: Channel) -> u8 {
        let channel = channel as u16;
        unsafe { inb(self.0 + channel) }
    }

    /// Writes the next count byte in the channel's programmed access sequence.
    ///
    /// # Safety
    /// The caller must have port I/O permission and coordinate access to the
    /// channel, including interrupt handlers, until all count bytes are written.
    pub unsafe fn write(&mut self, channel: Channel, value: u8) {
        let channel = channel as u16;
        unsafe {
            outb(self.0 + channel, value);
        }
    }

    /// Sends a control word to the PIT command port.
    ///
    /// # Safety
    /// The caller must have port I/O permission and issue a valid command
    /// with exclusive access to the affected channels, including any data
    /// reads or writes that complete the operation.
    pub unsafe fn write_command(&mut self, value: u8) {
        unsafe { outb(COMMAND_PORT, value) }
    }
}
