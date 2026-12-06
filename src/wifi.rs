//! Wi-Fi for the transfer screen: the device implementation runs `wifi-enable.sh` /
//! `wifi-disable.sh` (shipped next to the binary, run from tmpfs). The fake one only
//! records calls and listens on loopback.

use std::cell::RefCell;
use std::net::SocketAddr;
use std::rc::Rc;

pub trait Wifi {
    /// Bring Wi-Fi up and join the saved network. Ok = this device's IPv4 address.
    /// Err = last lines of the script's stderr; the script has already powered Wi-Fi off again.
    fn enable(&mut self) -> Result<String, String>;
    /// Power Wi-Fi off. Idempotent.
    fn disable(&mut self) -> Result<(), String>;
    /// Addresses to try binding the server to, in order.
    fn bind_addrs(&self) -> Vec<SocketAddr>;
    /// Wi-Fi transfer is installed (the library menu offers it only then).
    fn available(&self) -> bool;
}

/// Records "enable" / "disable" in call order (tests); `fail` makes `enable` fail;
/// `available` false hides the library menu's Wi-Fi button.
pub struct FakeWifi {
    pub fail: bool,
    pub available: bool,
    pub calls: Rc<RefCell<Vec<&'static str>>>,
}

impl FakeWifi {
    pub fn new(fail: bool) -> FakeWifi {
        FakeWifi { fail, available: true, calls: Default::default() }
    }
}

impl Wifi for FakeWifi {
    fn enable(&mut self) -> Result<String, String> {
        self.calls.borrow_mut().push("enable");
        if self.fail {
            return Err("wifi-enable.sh: no saved network found\nwifi-enable.sh: wpa_supplicant did not associate within 30 s\nwifi-enable.sh: powered Wi-Fi off\nwifi-enable.sh: failed".into());
        }
        Ok("127.0.0.1".into())
    }

    fn disable(&mut self) -> Result<(), String> {
        self.calls.borrow_mut().push("disable");
        Ok(())
    }

    fn bind_addrs(&self) -> Vec<SocketAddr> {
        vec![SocketAddr::from(([127, 0, 0, 1], 8080)), SocketAddr::from(([127, 0, 0, 1], 0))]
    }

    fn available(&self) -> bool {
        self.available
    }
}

#[cfg(target_os = "linux")]
pub use device::DeviceWifi;

#[cfg(target_os = "linux")]
mod device {
    use super::Wifi;
    use std::net::{Ipv4Addr, SocketAddr};
    use std::path::PathBuf;

    pub struct DeviceWifi {
        dir: PathBuf,
    }

    impl DeviceWifi {
        /// `dir` holds `wifi-enable.sh` and `wifi-disable.sh`.
        pub fn new(dir: PathBuf) -> DeviceWifi {
            DeviceWifi { dir }
        }
    }

    /// The last non-empty stdout line, if it is an IPv4 address.
    pub(super) fn parse_ip(stdout: &str) -> Result<String, String> {
        let last = stdout.lines().map(str::trim).filter(|l| !l.is_empty()).last().unwrap_or("");
        last.parse::<Ipv4Addr>()
            .map(|a| a.to_string())
            .map_err(|_| format!("wifi-enable.sh did not report an IP address (got {last:?})"))
    }

    impl Wifi for DeviceWifi {
        fn enable(&mut self) -> Result<String, String> {
            let out = crate::usb::run_script(&self.dir, "wifi-enable.sh")?;
            parse_ip(&out)
        }

        fn disable(&mut self) -> Result<(), String> {
            crate::usb::run_script(&self.dir, "wifi-disable.sh").map(|_| ())
        }

        fn bind_addrs(&self) -> Vec<SocketAddr> {
            vec![SocketAddr::from(([0, 0, 0, 0], 80)), SocketAddr::from(([0, 0, 0, 0], 8080))]
        }

        fn available(&self) -> bool {
            self.dir.join("wifi-enable.sh").exists()
        }
    }

    #[cfg(test)]
    mod tests {
        use super::parse_ip;

        #[test]
        fn last_line_must_be_an_ipv4_address() {
            assert_eq!(parse_ip("connecting\n192.168.1.23\n\n"), Ok("192.168.1.23".to_string()));
            assert!(parse_ip("192.168.1.23\nbusy").is_err());
            assert!(parse_ip("").is_err());
            assert!(parse_ip("999.1.1.1").is_err());
        }
    }
}
