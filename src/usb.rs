//! USB mass-storage export: detection and the enable/disable scripts.
//!
//! The device implementation reads sysfs and runs `usb-enable.sh` / `usb-disable.sh`
//! (shipped next to the binary, run from tmpfs). The fake one is driven by the
//! `usbplug`, `usbunplug` and `usbeject` script tokens on the host.

use std::cell::RefCell;
use std::rc::Rc;

pub trait Usb {
    /// A USB *host* (computer) is attached. Where the hardware cannot tell a computer
    /// from a plain charger this is the same as `power_present`.
    fn host_connected(&mut self) -> bool;
    /// Any external power / cable is present.
    fn power_present(&mut self) -> bool;
    /// While exported: the host ejected the drive (false if that cannot be detected).
    fn ejected(&mut self) -> bool;
    /// Unmount the partition and expose it to the host. `Err` carries the last lines of
    /// the script's stderr; the script has already restored the mount.
    fn enable(&mut self) -> Result<(), String>;
    /// Tear the export down and remount the partition.
    fn disable(&mut self) -> Result<(), String>;
}

/// Shared state of the fake: written by the script input, read by `FakeUsb`.
#[derive(Default)]
pub struct FakeState {
    /// A computer is attached (and so power is present).
    pub plugged: bool,
    /// A plain charger: power present, no computer.
    pub charger: bool,
    pub ejected: bool,
    pub fail: bool,
    /// "enable" / "disable" in call order (tests).
    pub calls: Vec<&'static str>,
}

pub type FakeShared = Rc<RefCell<FakeState>>;

pub struct FakeUsb {
    pub shared: FakeShared,
}

impl Usb for FakeUsb {
    fn host_connected(&mut self) -> bool {
        self.shared.borrow().plugged
    }

    fn power_present(&mut self) -> bool {
        let s = self.shared.borrow();
        s.plugged || s.charger
    }

    fn ejected(&mut self) -> bool {
        self.shared.borrow().ejected
    }

    fn enable(&mut self) -> Result<(), String> {
        let mut s = self.shared.borrow_mut();
        s.calls.push("enable");
        s.ejected = false;
        if s.fail {
            return Err("usb-enable.sh: umount /mnt/onboard: Device or resource busy\nusb-enable.sh: still held by pid 123 (folio)\nusb-enable.sh: remounted /mnt/onboard\nusb-enable.sh: failed".into());
        }
        Ok(())
    }

    fn disable(&mut self) -> Result<(), String> {
        let mut s = self.shared.borrow_mut();
        s.calls.push("disable");
        s.ejected = false;
        Ok(())
    }
}

/// Last `n` non-empty lines of `text`.
#[cfg(target_os = "linux")]
pub fn last_lines(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim_end).filter(|l| !l.is_empty()).collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

#[cfg(any(test, target_os = "linux"))]
/// Is a computer attached? Pure so it can be tested on the host.
///
/// Measured on a Clara BW (no `power_supply/usb` there):
/// - Mac:     `charger_type=SDP extcon=USB=1,USB_HOST=0` (once the first reading was
///   `charger_type=NONE` while extcon already said `USB=1`: charger_type lags)
/// - charger: `charger_type=DCP extcon=USB=0,USB_HOST=0`
/// - nothing: `charger_type=NONE extcon=USB=0,USB_HOST=0`
///
/// So a "usb" supply decides when it exists; else extcon `USB=1` or a charger_type of
/// SDP/CDP means a host; with neither readable, any external power counts.
pub fn is_host(
    usb_supply_online: Option<&str>,
    extcon_state: Option<&str>,
    charger_type: Option<&str>,
    power_present: bool,
) -> bool {
    if let Some(v) = usb_supply_online {
        return v.trim() == "1";
    }
    if extcon_state.is_some() || charger_type.is_some() {
        let extcon_usb = extcon_state.is_some_and(|s| s.lines().any(|l| l.trim() == "USB=1"));
        let data_port = matches!(charger_type.map(str::trim), Some("SDP" | "CDP"));
        return extcon_usb || data_port;
    }
    power_present
}

#[cfg(target_os = "linux")]
pub use device::{run_script, DeviceUsb};

#[cfg(target_os = "linux")]
mod device {
    use super::{is_host, last_lines, Usb};
    use std::path::PathBuf;
    use std::process::{Command, Stdio};

    /// Battery supplies to look at, in order (bd71827_bat is the Clara BW's, per KOReader's
    /// device table; the others are other Kobo generations).
    const BATTERIES: [&str; 3] =
        ["/sys/class/power_supply/bd71827_bat", "/sys/class/power_supply/battery", "/sys/class/power_supply/mc13892_bat"];
    /// Same path usb-enable.sh creates.
    const LUN_FILE: &str = "/sys/kernel/config/usb_gadget/g1/functions/mass_storage.0/lun.0/file";

    pub struct DeviceUsb {
        dir: PathBuf,
        /// Last logged inputs of `host_connected`, to log only changes.
        seen: String,
    }

    impl DeviceUsb {
        /// `dir` holds `usb-enable.sh` and `usb-disable.sh`.
        pub fn new(dir: PathBuf) -> DeviceUsb {
            DeviceUsb { dir, seen: String::new() }
        }

        fn run(&self, script: &str) -> Result<(), String> {
            run_script(&self.dir, script).map(|_| ())
        }
    }

    /// Run `sh <dir>/<script>` from `/` with stdin closed, logging its stderr. Ok carries
    /// stdout; Err carries the exit status and the last lines of stderr.
    pub fn run_script(dir: &std::path::Path, script: &str) -> Result<String, String> {
        let path = dir.join(script);
        log!("running {}", path.display());
        let out = Command::new("sh")
            .arg(&path)
            .current_dir("/")
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("cannot run {}: {e}", path.display()))?;
        let err = String::from_utf8_lossy(&out.stderr).into_owned();
        for l in err.lines() {
            log!("{script}: {l}");
        }
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            let tail = last_lines(&err, 8);
            Err(format!("{script} exited with {}\n{tail}", out.status))
        }
    }

    fn read(path: &str) -> Option<String> {
        std::fs::read_to_string(path).ok().map(|s| s.trim().to_string())
    }

    impl Usb for DeviceUsb {
        fn host_connected(&mut self) -> bool {
            let supply = read("/sys/class/power_supply/usb/online");
            let extcon = read("/sys/class/extcon/extcon0/state");
            let charger_type = read("/sys/class/power_supply/bd71827_bat/charger_type");
            let power = self.power_present();
            let host = is_host(supply.as_deref(), extcon.as_deref(), charger_type.as_deref(), power);
            let now = format!(
                "power={power} charger_type={} extcon={} host={host}",
                charger_type.as_deref().unwrap_or("?"),
                extcon.as_deref().unwrap_or("?").replace('\n', ",")
            );
            if now != self.seen {
                log!("usb: {now}");
                self.seen = now;
            }
            host
        }

        fn power_present(&mut self) -> bool {
            // KOReader (powerd.lua isChargingHW): charging == status != "Discharging".
            for b in BATTERIES {
                if let Some(s) = read(&format!("{b}/status")) {
                    return s != "Discharging";
                }
            }
            false
        }

        fn ejected(&mut self) -> bool {
            // After a host eject, f_mass_storage closes the backing file and `file` reads empty.
            matches!(read(LUN_FILE), Some(s) if s.is_empty())
        }

        fn enable(&mut self) -> Result<(), String> {
            self.run("usb-enable.sh")
        }

        fn disable(&mut self) -> Result<(), String> {
            self.run("usb-disable.sh")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::is_host;

    const MAC: &str = "USB=1\nUSB_HOST=0";
    const NONE: &str = "USB=0\nUSB_HOST=0";

    #[test]
    fn mac_is_a_host() {
        assert!(is_host(None, Some(MAC), Some("SDP"), true));
    }

    #[test]
    fn lagging_charger_type_still_a_host_by_extcon() {
        assert!(is_host(None, Some(MAC), Some("NONE"), true));
    }

    #[test]
    fn wall_charger_is_not_a_host() {
        assert!(!is_host(None, Some(NONE), Some("DCP"), true));
    }

    #[test]
    fn unplugged_is_not_a_host() {
        assert!(!is_host(None, Some(NONE), Some("NONE"), false));
    }

    #[test]
    fn charger_type_alone_decides_when_extcon_is_unreadable() {
        assert!(is_host(None, None, Some("SDP"), true));
        assert!(is_host(None, None, Some("CDP"), true));
        assert!(!is_host(None, None, Some("DCP"), true));
    }

    #[test]
    fn usb_supply_wins() {
        assert!(is_host(Some("1"), Some(NONE), Some("DCP"), false));
        assert!(!is_host(Some("0"), Some(MAC), Some("SDP"), true));
    }

    #[test]
    fn fallback_is_power_present() {
        assert!(is_host(None, None, None, true));
        assert!(!is_host(None, None, None, false));
    }
}
