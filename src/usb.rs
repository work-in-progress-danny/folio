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
    pub plugged: bool,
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
        self.shared.borrow().plugged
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

#[cfg(target_os = "linux")]
pub use device::DeviceUsb;

#[cfg(target_os = "linux")]
mod device {
    use super::{last_lines, Usb};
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
    }

    impl DeviceUsb {
        /// `dir` holds `usb-enable.sh` and `usb-disable.sh`.
        pub fn new(dir: PathBuf) -> DeviceUsb {
            DeviceUsb { dir }
        }

        fn run(&self, script: &str) -> Result<(), String> {
            let path = self.dir.join(script);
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
                Ok(())
            } else {
                let tail = last_lines(&err, 8);
                Err(format!("{script} exited with {}\n{tail}", out.status))
            }
        }
    }

    fn read(path: &str) -> Option<String> {
        std::fs::read_to_string(path).ok().map(|s| s.trim().to_string())
    }

    impl Usb for DeviceUsb {
        fn host_connected(&mut self) -> bool {
            // GUESS: a "usb" supply (if the kernel has one) reports a data host / SDP-CDP port;
            // otherwise fall back to "any external power".
            match read("/sys/class/power_supply/usb/online") {
                Some(v) => v == "1",
                None => self.power_present(),
            }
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
