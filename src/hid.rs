//! Talking to the keyboard through /dev/hidraw.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::time::Duration;

use crate::protocol::FEATURE_LEN;

const VID: u16 = 0x1038;
const PID: u16 = 0x1122;

/// Pause after each feature report. Override with KBD_COLOR_GAP_MS for testing.
static PACKET_GAP: std::sync::LazyLock<Duration> = std::sync::LazyLock::new(|| {
    let ms = std::env::var("KBD_COLOR_GAP_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(20);
    Duration::from_millis(ms)
});

extern "C" {
    fn ioctl(fd: i32, request: u64, ...) -> i32;
}

/// HIDIOCSFEATURE(len) = _IOC(_IOC_WRITE|_IOC_READ, 'H', 0x06, len)
const fn hidiocsfeature(len: usize) -> u64 {
    (3 << 30) | ((len as u64) << 16) | ((b'H' as u64) << 8) | 0x06
}

pub struct Keyboard {
    dev: File,
}

impl Keyboard {
    /// Open the keyboard's vendor-defined (usage page 0xFFC0) hidraw interface.
    pub fn open() -> Result<Self, String> {
        let path = find_device()?;
        let dev = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .map_err(|e| format!("cannot open {path}: {e} (try sudo)"))?;
        Ok(Self { dev })
    }

    pub fn send_feature(&self, pkt: &[u8]) -> Result<(), String> {
        assert_eq!(pkt.len(), FEATURE_LEN);
        let mut buf = pkt.to_vec();
        let ret = unsafe {
            ioctl(self.dev.as_raw_fd(), hidiocsfeature(FEATURE_LEN), buf.as_mut_ptr())
        };
        if ret < 0 {
            return Err(format!("feature report failed: {}", io::Error::last_os_error()));
        }
        // The controller acks the transfer but silently drops reports that arrive while
        // it is still processing the previous one, so give it time between packets.
        std::thread::sleep(*PACKET_GAP);
        Ok(())
    }

    pub fn send_output(&mut self, pkt: &[u8]) -> Result<(), String> {
        self.dev
            .write_all(pkt)
            .map_err(|e| format!("output report failed: {e}"))
    }
}

fn find_device() -> Result<String, String> {
    let want = format!("HID_ID=0003:{VID:08X}:{PID:08X}");
    let mut nodes: Vec<_> = fs::read_dir("/sys/class/hidraw")
        .map_err(|e| format!("cannot list /sys/class/hidraw: {e}"))?
        .flatten()
        .map(|e| e.path())
        .collect();
    nodes.sort();
    for node in nodes {
        let uevent = fs::read_to_string(node.join("device/uevent")).unwrap_or_default();
        let desc = fs::read(node.join("device/report_descriptor")).unwrap_or_default();
        if uevent.contains(&want) && desc.starts_with(&[0x06, 0xc0, 0xff]) {
            return Ok(format!("/dev/{}", node.file_name().unwrap().to_string_lossy()));
        }
    }
    Err("SteelSeries KLC keyboard (1038:1122) not found".into())
}
