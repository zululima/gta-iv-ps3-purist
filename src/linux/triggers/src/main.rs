// SPDX-License-Identifier: AGPL-3.0-or-later
// Sets the DualSense's adaptive triggers from what GTA IV's ps5-triggers.asi plugin sends, and
// buzzes RT's own motor on Xbox One and Series pads.
//
// systemd starts it from gta-iv-triggers.socket at the first datagram to 127.0.0.1:47612. A
// datagram is b"GT4T" and 22 bytes: the right trigger's effect (mode and 10 parameters), then the
// left one's, and from newer plugins a 23rd byte that counts the shots of single-shot guns. With no
// datagram for 2 s the triggers go back to off, and after 2 minutes the program exits.
//
// An Xbox pad needs the xone driver of https://github.com/TaitoUnited/xone, whose trigger_rumble
// file sets the trigger motors. RT buzzes for each single shot and while an automatic gun's pulse
// is on.
//
// The effects follow the pad last pressed, the one ps3-rumble.asi gives the game as its only pad,
// read here from the pads' input devices: the DualSense's triggers stay off while an Xbox pad is in
// use, and only the Xbox pad in use buzzes. Until a pad is pressed, the DualSense gets the effects
// and RT buzzes on each Xbox pad whose RT is pressed, or on every one when none is. The journal
// gets the pad in use and, whenever it changes, which pads RT buzzes on or why it found none.
//
// Run by hand with an effect, such as `gta-iv-triggers test 01 28 80`, it sets that effect on both
// DualSense triggers, prints what the controller reports, and turns them off again.
// `gta-iv-triggers xbox 25 80 3 500` buzzes RT on every Xbox pad 3 times, at 25 of 100 for 80 ms
// with 500 ms between, the defaults for what it leaves out.
//
// Built and installed from the repository's top folder with
//   cargo build --release --manifest-path src/linux/triggers/Cargo.toml
//   install -Dm755 src/linux/triggers/target/release/gta-iv-triggers ~/.local/bin/gta-iv-triggers
// GTA_IV_TRIGGERS_TEST_ROOT, which only tests set, puts /sys and /dev under another folder.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::{CStr, CString};
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::net::UdpSocket;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::process::exit;
use std::sync::OnceLock;
use std::thread::sleep;
use std::time::Duration;

const PORT: u16 = 47612;
const OFF: [u8; 11] = [0x05, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
const VIBRATE: u8 = 0x06;
const DUALSENSE: [&str; 2] = ["0000054C:00000CE6", "0000054C:00000DF2"];
const XBOX_STRENGTH: i64 = 25; // of 100
const XBOX_SHOT_MS: i64 = 80;
const EVIOCGABS: u32 = (2 << 30) | (24 << 16) | ((b'E' as u32) << 8) | 0x40; // plus the axis
const ABS_RZ: u16 = 0x05;
const EVENT_SIZE: usize = 24; // struct input_event: time, type, code, value
const EV_KEY: u16 = 1;
const EV_ABS: u16 = 3;
const BTN_SOUTH: u32 = 0x130;
const STICKS: [u16; 4] = [0x00, 0x01, 0x03, 0x04];
const TRIGGERS: [u16; 2] = [0x02, 0x05];
const HATS: [u16; 2] = [0x10, 0x11];

fn root(path: &str) -> String {
    static ROOT: OnceLock<String> = OnceLock::new();
    ROOT.get_or_init(|| std::env::var("GTA_IV_TRIGGERS_TEST_ROOT").unwrap_or_default())
        .clone()
        + path
}

fn mono() -> f64 {
    let mut t: libc::timespec = unsafe { std::mem::zeroed() };
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t) };
    t.tv_sec as f64 + t.tv_nsec as f64 / 1e9
}

/// The paths in dir whose names start with prefix, in the directory's own order; dirs keeps only
/// directories and links to one.
fn glob(dir: &str, prefix: &str, dirs: bool) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let path = format!("{dir}/{name}");
            let wanted = name.starts_with(prefix) && !name.starts_with('.');
            (wanted && (!dirs || Path::new(&path).is_dir())).then_some(path)
        })
        .collect()
}

fn basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn dirname(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn read_text(path: &str) -> io::Result<String> {
    fs::read(path).map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

fn writable(path: &str) -> bool {
    CString::new(path).is_ok_and(|path| unsafe { libc::access(path.as_ptr(), libc::W_OK) } == 0)
}

/// An error as "[Errno 5] Input/output error", in glibc's words also where musl's differ.
fn os_error(e: &io::Error) -> String {
    let Some(n) = e.raw_os_error() else {
        return e.to_string();
    };
    let text = match n {
        5 => "Input/output error",
        12 => "Cannot allocate memory",
        16 => "Device or resource busy",
        24 => "Too many open files",
        25 => "Inappropriate ioctl for device",
        36 => "File name too long",
        40 => "Too many levels of symbolic links",
        62 => "Timer expired",
        95 => "Operation not supported",
        107 => "Transport endpoint is not connected",
        108 => "Cannot send after transport endpoint shutdown",
        110 => "Connection timed out",
        _ => {
            let text = unsafe { CStr::from_ptr(libc::strerror(n)) };
            return format!("[Errno {n}] {}", text.to_string_lossy());
        }
    };
    format!("[Errno {n}] {text}")
}

/// x as Python prints a float, the form the xbox test's output has always had.
fn py_float(x: f64) -> String {
    if x == x.trunc() && x.abs() < 1e16 {
        format!("{x:.1}")
    } else if x.abs() >= 1e-4 && x.abs() < 1e16 {
        format!("{x}")
    } else {
        let text = format!("{x:e}");
        let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
        let exponent: i32 = exponent.parse().unwrap_or(0);
        let sign = if exponent < 0 { '-' } else { '+' };
        format!("{mantissa}e{sign}{:02}", exponent.abs())
    }
}

fn find() -> (Option<String>, bool) {
    let mut dirs = glob(&root("/sys/class/hidraw"), "hidraw", false);
    dirs.sort();
    for dir in dirs {
        let Ok(uevent) = read_text(&format!("{dir}/device/uevent")) else {
            continue;
        };
        if DUALSENSE.iter().any(|id| uevent.contains(id)) {
            let bus = uevent
                .split_once("HID_ID=")
                .map_or("", |(_, rest)| rest.get(..4).unwrap_or(rest));
            return (Some(root("/dev/") + basename(&dir)), bus == "0005");
        }
    }
    (None, false)
}

/// zlib's CRC-32 of the parts in turn.
fn crc32(parts: &[&[u8]]) -> u32 {
    let mut crc = !0u32;
    for &byte in parts.iter().flat_map(|part| part.iter()) {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg());
        }
    }
    !crc
}

fn set_blocking(file: &File, blocking: bool) {
    unsafe {
        let flags = libc::fcntl(file.as_raw_fd(), libc::F_GETFL);
        let flags = if blocking {
            flags & !libc::O_NONBLOCK
        } else {
            flags | libc::O_NONBLOCK
        };
        libc::fcntl(file.as_raw_fd(), libc::F_SETFL, flags);
    }
}

#[derive(Default)]
struct Pad {
    file: Option<File>,
    bluetooth: bool,
    seq: u8,
    path: Option<String>,
}

impl Pad {
    fn send(&mut self, right: &[u8], left: &[u8]) -> bool {
        for _ in 0..2 {
            if self.file.is_none() {
                (self.path, self.bluetooth) = find();
                let Some(path) = &self.path else {
                    return false;
                };
                match OpenOptions::new().read(true).write(true).open(path) {
                    Ok(file) => self.file = Some(file),
                    Err(_) => return false,
                }
            }
            let mut common = [0u8; 47];
            common[0] = 0x04 | 0x08; // only the right and left trigger effects change
            common[10..21].copy_from_slice(right);
            common[21..32].copy_from_slice(left);
            let report = if self.bluetooth {
                // 0x31, a sequence number in the high nibble, 0x10, the common part, and at 74 the
                // CRC-32 of 0xa2 and the bytes before it
                let mut report = vec![0u8; 78];
                report[..3].copy_from_slice(&[0x31, self.seq << 4, 0x10]);
                self.seq = (self.seq + 1) & 15;
                report[3..50].copy_from_slice(&common);
                let crc = crc32(&[&[0xa2], &report[..74]]);
                report[74..].copy_from_slice(&crc.to_le_bytes());
                report
            } else {
                let mut report = vec![0u8; 63];
                report[0] = 0x02;
                report[1..48].copy_from_slice(&common);
                report
            };
            if self
                .file
                .as_mut()
                .is_some_and(|file| file.write(&report).is_ok())
            {
                return true;
            }
            self.file = None;
        }
        false
    }

    /// The trigger state bytes of a fresh USB input report, right then left: 09 or 19 when off.
    fn effects(&mut self) -> Option<String> {
        if self.bluetooth {
            return None;
        }
        let file = self.file.as_mut()?;
        let mut data = [0u8; 64];
        set_blocking(file, false);
        while matches!(file.read(&mut data), Ok(n) if n > 0) {}
        set_blocking(file, true);
        match file.read(&mut data) {
            Ok(n) if n > 43 => Some(format!("{:02x} {:02x}", data[42], data[43])),
            Ok(n) => fail(&format!("the DualSense sent a report of {n} bytes")),
            Err(e) => fail(&format!("reading the DualSense failed: {}", os_error(&e))),
        }
    }
}

fn fail(text: &str) -> ! {
    eprintln!("{text}");
    exit(1)
}

fn open_event(node: &str) -> Option<File> {
    let path = root("/dev/input/") + node;
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .ok()
}

/// struct input_absinfo of an axis: value, minimum, maximum, fuzz, flat, resolution.
fn absinfo(file: &File, axis: u16) -> Option<[i32; 6]> {
    let mut info = [0i32; 6];
    let request = EVIOCGABS + axis as u32;
    let result = unsafe { libc::ioctl(file.as_raw_fd(), request as _, info.as_mut_ptr()) };
    (result >= 0).then_some(info)
}

/// The input device nodes, such as event25, under the folder of an Xbox pad's trigger_rumble file.
fn event_nodes(pad: &str) -> Vec<String> {
    let inputs = glob(&format!("{}/input", dirname(pad)), "input", true);
    inputs
        .iter()
        .flat_map(|input| glob(input, "event", false))
        .collect()
}

#[derive(Default)]
struct Xbox {
    on: BTreeSet<String>,
    said: Option<String>,
}

impl Xbox {
    /// Prints what a buzz found when it differs from what the last one found.
    fn say(&mut self, text: String) {
        if self.said.as_ref() != Some(&text) {
            println!("{text}");
            self.said = Some(text);
        }
    }

    fn pads() -> Vec<String> {
        let gips = glob(&root("/sys/bus/xone-gip/devices"), "", true);
        let mut pads: Vec<String> = gips
            .into_iter()
            .map(|gip| gip + "/trigger_rumble")
            .filter(|f| writable(f))
            .collect();
        pads.sort();
        pads
    }

    /// How far RT is pressed, 0 to 1, or None when its input device cannot be read.
    fn rt(pad: &str) -> Option<f64> {
        let node = event_nodes(pad).into_iter().next()?;
        let [value, low, high, ..] = absinfo(&open_event(basename(&node))?, ABS_RZ)?;
        Some((value as i64 - low as i64) as f64 / (high as i64 - low as i64).max(1) as f64)
    }

    fn write(&mut self, pad: &str, strength: i64) {
        let failed = match OpenOptions::new().write(true).open(pad) {
            Ok(mut file) => file
                .write(format!("0 {strength}").as_bytes())
                .err()
                .map(|e| os_error(&e)),
            Err(e) => Some(format!("{}: '{pad}'", os_error(&e))),
        };
        if let Some(text) = failed {
            self.say(format!("RT write to {pad} failed: {text}"));
        }
    }

    fn node(pad: &str) -> Option<String> {
        event_nodes(pad)
            .first()
            .map(|node| basename(node).to_string())
    }

    /// in_use: the pad in use as Watch names it, or None to buzz the pads whose RT is held.
    fn buzz(&mut self, strength: i64, every: bool, in_use: Option<&str>) {
        if strength == 0 {
            for pad in std::mem::take(&mut self.on) {
                self.write(&pad, 0);
            }
            return;
        }
        if in_use == Some("dualsense") {
            return;
        }
        let mut pads = Self::pads();
        if let Some(node) = in_use {
            pads.retain(|pad| Self::node(pad).as_deref() == Some(node));
        } else if !every {
            let held: Vec<String> = pads
                .iter()
                .filter(|pad| Self::rt(pad).unwrap_or(0.0) > 0.25)
                .cloned()
                .collect();
            if !held.is_empty() {
                pads = held;
            }
        }
        let names: Vec<&str> = pads.iter().map(|pad| basename(dirname(pad))).collect();
        self.say(if pads.is_empty() {
            let on = in_use.map_or(String::new(), |node| format!(" on {node}"));
            format!("RT buzz found no Xbox pad{on} with a writable trigger_rumble file")
        } else {
            format!("RT buzzes on {}", names.join(", "))
        });
        for pad in pads {
            self.write(&pad, strength);
            self.on.insert(pad);
        }
    }
}

fn has_key(bitmap: &str, key: u32) -> bool {
    let words: Vec<&str> = bitmap.split_whitespace().collect();
    let i = words.len() as i64 - 1 - (key / 64) as i64;
    i >= 0 && u64::from_str_radix(words[i as usize], 16).is_ok_and(|w| (w >> (key % 64)) & 1 == 1)
}

struct Device {
    node: String,
    file: File,
    name: String,
    ranges: HashMap<u16, (i32, i32)>,
    held: HashSet<u16>,
}

/// Which pad was pressed last: "dualsense", an Xbox pad's input device such as "event25", or None
/// before the first press. A press is a button, the D-pad, a trigger past a quarter or a stick past
/// 30% of its travel from the centre, as ps3-rumble.asi counts them.
#[derive(Default)]
struct Watch {
    devices: Vec<Device>,
    active: Option<String>,
    scanned: f64,
}

impl Watch {
    fn scan(&mut self) {
        let mut found: Vec<(String, String)> = Vec::new();
        for dir in glob(&root("/sys/class/input"), "event", false) {
            let Ok(vendor) = read_text(&format!("{dir}/device/id/vendor")) else {
                continue;
            };
            let Ok(keys) = read_text(&format!("{dir}/device/capabilities/key")) else {
                continue;
            };
            let vendor = vendor.trim();
            if vendor != "28de" && has_key(&keys, BTN_SOUTH) {
                // 28de: Steam's own virtual pads
                let node = basename(&dir).to_string();
                let name = if vendor == "054c" {
                    "dualsense".to_string()
                } else {
                    node.clone()
                };
                found.push((node, name));
            }
        }
        self.devices
            .retain(|device| found.iter().any(|(node, _)| *node == device.node));
        for (node, name) in found {
            if self.devices.iter().any(|device| device.node == node) {
                continue;
            }
            let Some(file) = open_event(&node) else {
                continue;
            };
            let axes = STICKS.iter().chain(&TRIGGERS).chain(&HATS);
            let ranges = axes
                .filter_map(|&axis| absinfo(&file, axis).map(|info| (axis, (info[1], info[2]))))
                .collect();
            self.devices.push(Device {
                node,
                file,
                name,
                ranges,
                held: HashSet::new(),
            });
        }
    }

    /// Reads what the pads sent since the last call; true when another pad took over.
    fn poll(&mut self) -> bool {
        if mono() - self.scanned > 3.0 {
            self.scan();
            self.scanned = mono();
        }
        let before = self.active.clone();
        let mut data = [0u8; EVENT_SIZE * 64];
        self.devices.retain_mut(|device| {
            loop {
                let n = match device.file.read(&mut data) {
                    Ok(0) => return true,
                    Ok(n) => n,
                    Err(e) if e.kind() == ErrorKind::WouldBlock => return true,
                    Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                    Err(_) => return false,
                };
                for event in data[..n].as_chunks::<EVENT_SIZE>().0 {
                    let kind = u16::from_ne_bytes([event[16], event[17]]);
                    let code = u16::from_ne_bytes([event[18], event[19]]);
                    let value = i32::from_ne_bytes([event[20], event[21], event[22], event[23]]);
                    let mut pressed = kind == EV_KEY && value == 1;
                    if kind == EV_ABS
                        && let Some(&(low, high)) = device.ranges.get(&code)
                    {
                        let (v, low, high) = (value as f64, low as f64, high as f64);
                        let on = if HATS.contains(&code) {
                            value != 0
                        } else if TRIGGERS.contains(&code) {
                            v > low + (high - low) / 4.0
                        } else {
                            (v - (low + high) / 2.0).abs() > (high - low) * 0.15
                        };
                        pressed = on && !device.held.contains(&code);
                        if on {
                            device.held.insert(code);
                        } else {
                            device.held.remove(&code);
                        }
                    }
                    if pressed {
                        self.active = Some(device.name.clone());
                    }
                }
            }
        });
        if self.active != before {
            println!("pad in use: {}", self.active.as_deref().unwrap_or("None"));
        }
        self.active != before
    }
}

/// Whether systemd passed the socket of gta-iv-triggers.socket as fd 3.
fn activated() -> bool {
    std::env::var("LISTEN_FDS").as_deref() == Ok("1")
        && std::env::var("LISTEN_PID")
            .ok()
            .is_none_or(|pid| pid == std::process::id().to_string())
}

/// A datagram of up to buf's length, or None when none came in timeout seconds.
fn receive(socket: &UdpSocket, buf: &mut [u8], timeout: f64) -> Option<usize> {
    let deadline = mono() + timeout;
    let mut left = timeout;
    while left >= 0.0 {
        let mut fd = libc::pollfd {
            fd: socket.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        if unsafe { libc::poll(&mut fd, 1, (left * 1000.0).ceil() as libc::c_int) } == 0 {
            return None;
        }
        match socket.recv(buf) {
            Ok(n) => return Some(n),
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
            Err(e) => fail(&format!("receiving a datagram failed: {}", os_error(&e))),
        }
        left = deadline - mono();
    }
    None
}

fn serve() {
    let socket = if activated() {
        unsafe { UdpSocket::from_raw_fd(3) }
    } else {
        UdpSocket::bind(("127.0.0.1", PORT)).unwrap_or_else(|e| {
            fail(&format!(
                "cannot listen on 127.0.0.1:{PORT}: {}",
                os_error(&e)
            ))
        })
    };
    if let Err(e) = socket.set_nonblocking(true) {
        fail(&format!("the socket failed: {}", os_error(&e)));
    }
    let off2 = [OFF, OFF].concat();
    let mut pad = Pad::default();
    let mut xbox = Xbox::default();
    let mut watch = Watch::default();
    let mut using: Option<String> = None;
    let mut current: Option<Vec<u8>> = None;
    let mut shots: Option<u8> = None;
    let mut pulse = false; // an automatic gun's pulse is on
    let mut until = 0.0; // when a single shot's buzz ends
    let mut heard = mono();
    let mut data = [0u8; 64];
    while mono() - heard < 120.0 {
        let now = mono();
        // the pads are read at least every 0.1 s, so a press waits no longer in their input queues
        let timeout = if until > now {
            f64::min(0.1, until - now)
        } else {
            0.1
        };
        watch.poll();
        let Some(n) = receive(&socket, &mut data, timeout) else {
            let now = mono();
            if until != 0.0 && now >= until {
                until = 0.0;
                if !pulse {
                    xbox.buzz(0, false, None);
                }
            }
            if now - heard >= 2.0 {
                if current.as_ref() != Some(&off2) && pad.send(&OFF, &OFF) {
                    current = Some(off2.clone());
                }
                if pulse {
                    pulse = false;
                    xbox.buzz(0, false, None);
                }
            }
            continue;
        };
        if !(n == 26 || n == 27) || &data[..4] != b"GT4T" {
            continue;
        }
        heard = mono();
        watch.poll();
        if watch.active != using {
            using = watch.active.clone();
            xbox.buzz(0, false, None);
            if pulse {
                xbox.buzz(XBOX_STRENGTH, false, watch.active.as_deref());
            }
        }
        let want = match watch.active.as_deref() {
            None | Some("dualsense") => data[4..26].to_vec(),
            Some(_) => off2.clone(),
        };
        if current.as_ref() != Some(&want) && pad.send(&want[..11], &want[11..]) {
            current = Some(want);
        }
        if (data[4] == VIBRATE) != pulse {
            pulse = !pulse;
            if pulse || until == 0.0 {
                let strength = if pulse { XBOX_STRENGTH } else { 0 };
                xbox.buzz(strength, false, watch.active.as_deref());
            }
        }
        if n == 27 {
            if shots.is_some_and(|shots| data[26] != shots) {
                until = heard + XBOX_SHOT_MS as f64 / 1000.0;
                xbox.buzz(XBOX_STRENGTH, false, watch.active.as_deref());
            }
            shots = Some(data[26]);
        }
    }
    pad.send(&OFF, &OFF);
    xbox.buzz(0, false, None);
}

fn test(args: &[String]) {
    let mut effect = [0u8; 11];
    for (i, arg) in args.iter().enumerate() {
        let digits = arg.trim();
        let digits = digits
            .strip_prefix("0x")
            .or(digits.strip_prefix("0X"))
            .unwrap_or(digits);
        let Ok(byte) = u8::from_str_radix(digits, 16) else {
            fail(&format!("not a byte in hex: {arg}"));
        };
        if i < effect.len() {
            effect[i] = byte;
        }
    }
    let mut pad = Pad::default();
    if !pad.send(&effect, &effect) {
        fail("no DualSense found");
    }
    let bus = if pad.bluetooth { "bluetooth" } else { "usb" };
    println!("{} {bus}", pad.path.as_deref().unwrap_or("None"));
    for _ in 0..5 {
        let state = pad.effects().unwrap_or("None".into());
        println!("trigger state, right and left: {state}");
        sleep(Duration::from_secs(1));
    }
    pad.send(&OFF, &OFF);
    sleep(Duration::from_millis(200));
    println!("after off: {}", pad.effects().unwrap_or("None".into()));
}

fn test_xbox(args: &[String]) {
    let mut values = [XBOX_STRENGTH, XBOX_SHOT_MS, 3, 500];
    for (i, arg) in args.iter().enumerate() {
        let Ok(value) = arg.trim().parse::<i64>() else {
            fail(&format!("not a whole number: {arg}"));
        };
        if i < values.len() {
            values[i] = value;
        }
    }
    let [strength, ms, count, gap] = values;
    let mut xbox = Xbox::default();
    let pads = Xbox::pads();
    if pads.is_empty() {
        fail("no Xbox pad with a writable trigger_rumble file found");
    }
    for pad in &pads {
        let rt = Xbox::rt(pad).map_or("None".into(), py_float);
        println!("{} RT pressed: {rt}", dirname(pad));
    }
    for _ in 0..count {
        if ms < 0 || gap < 0 {
            fail("sleep length must be non-negative");
        }
        xbox.buzz(strength, true, None);
        sleep(Duration::from_millis(ms as u64));
        xbox.buzz(0, false, None);
        sleep(Duration::from_millis(gap as u64));
    }
}

fn main() {
    let args: Vec<String> = std::env::args_os()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    if args.len() > 2 && args[1] == "test" {
        test(&args[2..]);
    } else if args.len() > 1 && args[1] == "xbox" {
        test_xbox(&args[2..]);
    } else {
        serve();
    }
}
