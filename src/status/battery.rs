//! Only the built-in power source. A USB device or UPS should never become
//! the laptop charge icon. Keep no device identifier, capacity or history.
use super::{CFArrayGetCount, CFArrayGetValueAtIndex, CFRelease, Ptr};
use crate::mac::{get, string};
use objc2::{msg_send, runtime::AnyObject};

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOPSCopyPowerSourcesInfo() -> Ptr;
    fn IOPSCopyPowerSourcesList(blob: Ptr) -> Ptr;
    fn IOPSGetPowerSourceDescription(blob: Ptr, source: Ptr) -> *const AnyObject;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
    pub plugged: bool,
}
impl Battery {
    fn internal(
        kind: &str,
        present: bool,
        current: i64,
        max: i64,
        charging: bool,
        ac: bool,
    ) -> Option<Self> {
        if kind != "InternalBattery" || !present || max <= 0 || current < 0 {
            return None;
        }
        let percent = (current as f64 / max as f64 * 100.).round().min(100.) as u8;
        Some(Self {
            percent,
            charging,
            plugged: ac || charging,
        })
    }
    pub fn read() -> Result<Option<Self>, ()> {
        // IOPSGetPowerSourceDescription borrows the snapshot. Release
        // the two Copy results only after converting all the values.
        unsafe {
            let info = IOPSCopyPowerSourcesInfo();
            if info.is_null() {
                return Err(());
            }
            let list = IOPSCopyPowerSourcesList(info);
            if list.is_null() {
                CFRelease(info);
                return Err(());
            }
            let mut incomplete = false;
            let value = (0..CFArrayGetCount(list)).find_map(|i| {
                let item = CFArrayGetValueAtIndex(list, i);
                let Some(d) = IOPSGetPowerSourceDescription(info, item).as_ref() else {
                    incomplete = true;
                    return None;
                };
                let Some(kind) = get(d, "Type") else {
                    incomplete = true;
                    return None;
                };
                if string(&kind) != "InternalBattery" {
                    return None;
                }
                let number = |k| -> Option<i64> {
                    let val = get(d, k)?;
                    Some(msg_send![&*val, longLongValue])
                };
                if number("Is Present") == Some(0) {
                    return None;
                }
                incomplete = true;
                Self::internal(
                    "InternalBattery",
                    number("Is Present") != Some(0),
                    number("Current Capacity")?,
                    number("Max Capacity")?,
                    number("Is Charging") == Some(1),
                    get(d, "Power Source State").is_some_and(|v| string(&v) == "AC Power"),
                )
            });
            CFRelease(list);
            CFRelease(info);
            if incomplete && value.is_none() {
                Err(())
            } else {
                Ok(value)
            }
        }
    }
    pub fn label(self) -> String {
        let detail = if self.charging {
            "充電中"
        } else if self.plugged {
            "電源に接続"
        } else {
            "バッテリー駆動"
        };
        format!("{}%　{detail}", self.percent)
    }
}
#[test]
fn only_a_present_internal_battery_with_valid_capacity_is_shown() {
    let read = Battery::internal;
    assert_eq!(read("UPS", true, 50, 100, false, false), None);
    assert_eq!(read("InternalBattery", false, 50, 100, false, false), None);
    assert_eq!(read("InternalBattery", true, 1, 0, false, false), None);
    assert_eq!(read("InternalBattery", true, -1, 100, false, false), None);
    assert_eq!(
        read("InternalBattery", true, 1324, 2048, true, false)
            .unwrap()
            .label(),
        "65%　充電中"
    );
    assert_eq!(
        read("InternalBattery", true, 400, 100, false, true)
            .unwrap()
            .label(),
        "100%　電源に接続"
    );
    assert_eq!(
        read("InternalBattery", true, 0, 100, false, false)
            .unwrap()
            .percent,
        0
    );
}
