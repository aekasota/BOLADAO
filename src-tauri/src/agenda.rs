use chrono::{Datelike, Local, Timelike};
use serde::{Deserialize, Serialize};
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Agenda {
    pub days: Vec<u8>,
    pub periods: Vec<Band>,
    pub pause_resumable: bool,
    pub skip_missed: bool,
    pub start: Option<u16>,
    pub end: Option<u16>,
    pub wait: bool,
    pub on_ac: bool,
    pub stay_awake: bool,
    pub rate: u64,
}
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Band {
    pub start: u16,
    pub end: u16,
    pub rate: u64,
    #[serde(default)]
    pub days: Vec<u8>,
}
impl Agenda {
    fn effective_rate(&self, day: u8, minute: u16) -> u64 {
        let mut rate = if self.includes_day(day, minute) {
            self.rate
        } else {
            0
        };
        for p in &self.periods {
            let band = Agenda {
                start: Some(p.start),
                end: Some(p.end),
                days: p.days.clone(),
                ..Default::default()
            };
            if p.start < 1440
                && p.end < 1440
                && p.start != p.end
                && band.includes_day(day, minute)
                && p.rate > 0
                && (rate == 0 || p.rate < rate)
            {
                rate = p.rate
            }
        }
        rate
    }
    pub fn inside(&self, now: u16) -> bool {
        match (self.start, self.end) {
            (Some(a), Some(b)) if a < 1440 && b < 1440 && a != b => {
                if a < b {
                    now >= a && now < b
                } else {
                    now >= a || now < b
                }
            }
            _ => true,
        }
    }
    fn includes_day(&self, day: u8, minute: u16) -> bool {
        let overnight = matches!((self.start,self.end),(Some(a),Some(b)) if a>b && minute<b);
        let start_day = if overnight { (day + 6) % 7 } else { day };
        (self.days.is_empty() || self.days.contains(&start_day)) && self.inside(minute)
    }
    pub fn current(&self) -> (bool, u64) {
        let (window, battery, rate) = self.conditions();
        (!window && !battery, rate)
    }
    pub fn conditions(&self) -> (bool, bool, u64) {
        let now = Local::now();
        let inside = self.includes_day(
            now.weekday().num_days_from_sunday() as u8,
            (now.num_seconds_from_midnight() / 60) as u16,
        );
        (
            self.wait && !inside,
            self.on_ac && battery(),
            self.effective_rate(
                now.weekday().num_days_from_sunday() as u8,
                (now.num_seconds_from_midnight() / 60) as u16,
            ),
        )
    }
}
#[cfg(windows)]
pub(crate) fn battery() -> bool {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    // The OS writes the entire SYSTEM_POWER_STATUS on success.
    unsafe {
        let mut info: SYSTEM_POWER_STATUS = std::mem::zeroed();
        GetSystemPowerStatus(&mut info) != 0 && info.ACLineStatus == 0
    }
}
#[cfg(target_os = "linux")]
pub(crate) fn battery() -> bool {
    on_battery_in(std::path::Path::new("/sys/class/power_supply"))
}
#[cfg(not(any(windows, target_os = "linux")))]
pub(crate) fn battery() -> bool {
    false
}
/// Linux: a system battery is discharging and no charger (mains or USB) is online. The battery
/// of a device, such as a wireless mouse, never counts.
#[cfg(any(target_os = "linux", test))]
fn on_battery_in(root: &std::path::Path) -> bool {
    let field = |dir: &std::path::Path, name: &str| {
        std::fs::read_to_string(dir.join(name))
            .map(|v| v.trim().to_owned())
            .unwrap_or_default()
    };
    let mut discharging = false;
    for dir in std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
    {
        match field(&dir, "type").as_str() {
            "Mains" | "USB" if field(&dir, "online") == "1" => return false,
            "Battery" if field(&dir, "scope") != "Device" => {
                discharging |= field(&dir, "status") == "Discharging"
            }
            _ => {}
        }
    }
    discharging
}
#[tauri::command]
pub fn wait_reasons(
    state: tauri::State<'_, crate::ipc::AppState>,
) -> std::collections::HashMap<uuid::Uuid, Vec<String>> {
    state.queue.wait_reasons()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn friday_runs_into_saturday() {
        let rule = Agenda {
            days: vec![5],
            start: Some(1320),
            end: Some(180),
            ..Default::default()
        };
        assert!(rule.includes_day(5, 1320) && rule.includes_day(6, 179));
        assert!(
            !rule.includes_day(5, 179) && !rule.includes_day(6, 180) && !rule.includes_day(6, 1320)
        );
    }
    #[test]
    fn most_restrictive_band_crosses_midnight() {
        let a = Agenda {
            periods: vec![
                Band {
                    days: vec![5],
                    start: 1380,
                    end: 120,
                    rate: 200,
                },
                Band {
                    days: vec![6],
                    start: 60,
                    end: 180,
                    rate: 100,
                },
            ],
            ..Default::default()
        };
        assert_eq!(a.effective_rate(6, 40), 200);
        assert_eq!(a.effective_rate(6, 60), 100);
        assert_eq!(a.effective_rate(6, 180), 0);
    }
    #[test]
    fn linux_power_supplies_tell_a_discharging_battery_from_the_charger() {
        let dir = tempfile::tempdir().unwrap();
        let supply = |name: &str, fields: &[(&str, &str)]| {
            let d = dir.path().join(name);
            std::fs::create_dir_all(&d).unwrap();
            for (field, value) in fields {
                std::fs::write(d.join(field), format!("{value}\n")).unwrap();
            }
        };
        // A desktop, even with a wireless mouse that reports its own battery.
        assert!(!on_battery_in(dir.path()));
        supply(
            "hidpp_battery_0",
            &[
                ("type", "Battery"),
                ("scope", "Device"),
                ("status", "Discharging"),
            ],
        );
        assert!(!on_battery_in(dir.path()));
        // A laptop on the charger, then unplugged.
        supply("BAT0", &[("type", "Battery"), ("status", "Charging")]);
        supply("AC", &[("type", "Mains"), ("online", "1")]);
        assert!(!on_battery_in(dir.path()));
        supply("BAT0", &[("type", "Battery"), ("status", "Discharging")]);
        supply("AC", &[("type", "Mains"), ("online", "0")]);
        assert!(on_battery_in(dir.path()));
        // A USB-C charger counts as the outlet.
        supply(
            "ucsi-source-psy-USBC000-001",
            &[("type", "USB"), ("online", "1")],
        );
        assert!(!on_battery_in(dir.path()));
    }

    #[test]
    fn overnight() {
        let rule = Agenda {
            start: Some(23 * 60),
            end: Some(6 * 60),
            ..Agenda::default()
        };
        assert!(rule.inside(0) && rule.inside(23 * 60) && rule.inside(5 * 60 + 59));
        assert!(!rule.inside(360) && !rule.inside(12 * 60));
        assert!(Agenda::default().inside(1000));
    }
}

#[tauri::command]
pub fn start_once(state: tauri::State<'_, crate::ipc::AppState>, id: uuid::Uuid) {
    state.queue.start_once(id)
}
