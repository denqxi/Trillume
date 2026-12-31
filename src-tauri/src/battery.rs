//! The battery level and whether the PC is plugged in.
use serde::Serialize;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Battery {
    pub percent: u8,
    pub plugged_in: bool,
    /// False while plugged in but full, or held at a charge limit.
    pub charging: bool,
}

/// `None` on a PC without a battery.
pub fn read() -> Option<Battery> {
    let mut status = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut status) }.ok()?;
    parse(status.ACLineStatus, status.BatteryFlag, status.BatteryLifePercent)
}

fn parse(power_line: u8, flags: u8, percent: u8) -> Option<Battery> {
    const CHARGING: u8 = 8;
    const NO_BATTERY: u8 = 128;
    const UNKNOWN: u8 = 255;
    if flags == UNKNOWN || flags & NO_BATTERY != 0 || percent > 100 {
        return None;
    }
    Some(Battery { percent, plugged_in: power_line == 1, charging: flags & CHARGING != 0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_power_codes_become_a_battery() {
        let is = |percent, plugged_in, charging| Some(Battery { percent, plugged_in, charging });
        assert_eq!(parse(0, 0, 64), is(64, false, false));
        assert_eq!(parse(1, 8, 64), is(64, true, true));
        assert_eq!(parse(1, 1, 100), is(100, true, false));
        assert_eq!(parse(0, 4, 3), is(3, false, false));
        assert_eq!(parse(1, 128, 255), None);
        assert_eq!(parse(255, 255, 255), None);
    }
}
