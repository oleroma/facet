//! Reads finger positions straight from a precision touchpad. Windows turns two fingers into either scrolling or
//! pinching, never both at once, so the view gets the fingers themselves.

use crate::state::Line;
use facet_view::camera::TurnKey;
use facet_view::pad::Finger;
use std::collections::HashMap;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Devices::HumanInterfaceDevice as hid;
use windows_sys::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};
use windows_sys::Win32::UI::Input::{
    GetRawInputData, GetRawInputDeviceInfoW, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT, RIDEV_INPUTSINK, RIDI_PREPARSEDDATA, RIM_TYPEHID, RegisterRawInputDevices,
};
use windows_sys::Win32::UI::WindowsAndMessaging as win;

const PAGE_DESKTOP: u16 = 0x01;
const PAGE_DIGITIZER: u16 = 0x0d;
const TOUCHPAD: u16 = 0x05;
const FINGER: u16 = 0x22;
const TIP: u16 = 0x42;
const CONFIDENCE: u16 = 0x47;
const CONTACT_ID: u16 = 0x51;
const CONTACT_COUNT: u16 = 0x54;
const X: u16 = 0x30;
const Y: u16 = 0x31;
/// The HID units of length, and their millimetres.
const UNITS: [(u32, f64); 2] = [(0x11, 10.), (0x13, 25.4)];
/// Used when a touchpad does not say how big it is.
const USUAL_WIDTH_MM: f64 = 105.;
/// What `GetRawInputData` answers when it fails.
const FAILED: u32 = u32::MAX;
/// Room for one message, in eight-byte steps so that it is aligned. A touchpad's takes far less.
const ROOM: usize = 2048;
/// The two numbers between a message's header and its first report.
const COUNTS: usize = 8;
const KEYS: [(u16, TurnKey); 3] = [(VK_SHIFT, TurnKey::Shift), (VK_CONTROL, TurnKey::Ctrl), (VK_MENU, TurnKey::Alt)];

/// One finger's part of a report.
#[derive(Clone, Copy)]
struct Slot {
    finger: Finger,
    tip: bool,
    /// A palm is reported without confidence.
    sure: bool,
}

/// Puts together the fingers of one moment, which some touchpads split over several reports.
#[derive(Default)]
struct Frames {
    need: usize,
    got: Vec<Slot>,
}

impl Frames {
    /// The fingers on the pad once all are in. Only the first report has a count.
    fn add(&mut self, count: usize, slots: &[Slot]) -> Option<Vec<Finger>> {
        if count > 0 {
            self.need = count;
            self.got.clear();
        }
        if self.need == 0 {
            return None;
        }
        self.got.extend(slots.iter().take(self.need - self.got.len()));
        if self.got.len() < self.need {
            return None;
        }
        self.need = 0;
        Some(self.got.iter().filter(|s| s.tip && s.sure).map(|s| s.finger).collect())
    }
}

/// An axis as the touchpad describes it: its length in steps and in units.
struct Axis {
    unit: u32,
    exponent: u32,
    steps: i32,
    length: i32,
}

impl Axis {
    fn of(v: &hid::HIDP_VALUE_CAPS) -> Axis {
        Axis { unit: v.Units, exponent: v.UnitsExp, steps: v.LogicalMax - v.LogicalMin, length: v.PhysicalMax - v.PhysicalMin }
    }
    /// Millimetres per step, if the touchpad says.
    fn millimetres(&self) -> Option<f64> {
        let size = UNITS.iter().find(|u| u.0 == self.unit)?.1;
        if self.length <= 0 || self.steps <= 0 {
            return None;
        }
        // The exponent is a signed number of four bits.
        let e = (self.exponent & 0xf) as i32;
        let e = if e > 7 { e - 16 } else { e };
        Some(f64::from(self.length) * 10f64.powi(e) * size / f64::from(self.steps))
    }
}

/// What a touchpad's reports look like: its finger collections and the size of its steps.
struct Pad {
    about: Vec<u64>,
    links: Vec<u16>,
    counter: u16,
    step: [f64; 2],
    frames: Frames,
}

fn usage_of(v: &hid::HIDP_VALUE_CAPS) -> u16 {
    // SAFETY: both forms start with the usage, or the first of a range.
    unsafe { v.Anonymous.NotRange.Usage }
}

impl Pad {
    fn describe(device: HANDLE) -> Option<Pad> {
        let mut size = 0;
        // SAFETY: without a buffer the call only writes the size.
        unsafe { GetRawInputDeviceInfoW(device, RIDI_PREPARSEDDATA, null_mut(), &mut size) };
        let mut about = vec![0u64; (size as usize).div_ceil(size_of::<u64>())];
        if about.is_empty() {
            return None;
        }
        // SAFETY: the buffer holds at least `size` bytes.
        if unsafe { GetRawInputDeviceInfoW(device, RIDI_PREPARSEDDATA, about.as_mut_ptr().cast(), &mut size) } == FAILED {
            return None;
        }
        let data = about.as_ptr() as hid::PHIDP_PREPARSED_DATA;
        // SAFETY: plain numbers, for which zero is a value.
        let mut caps: hid::HIDP_CAPS = unsafe { std::mem::zeroed() };
        // SAFETY: `data` is what Windows gave for this device, and `caps` is written whole.
        if unsafe { hid::HidP_GetCaps(data, &mut caps) } != hid::HIDP_STATUS_SUCCESS || (caps.UsagePage, caps.Usage) != (PAGE_DIGITIZER, TOUCHPAD) {
            return None;
        }
        let mut count = caps.NumberInputValueCaps;
        // SAFETY: as above.
        let mut values: Vec<hid::HIDP_VALUE_CAPS> = vec![unsafe { std::mem::zeroed() }; count as usize];
        // SAFETY: `values` has room for `count` entries.
        if count == 0 || unsafe { hid::HidP_GetValueCaps(hid::HidP_Input, values.as_mut_ptr(), &mut count, data) } != hid::HIDP_STATUS_SUCCESS {
            return None;
        }
        values.truncate(count as usize);
        let axis = |usage| values.iter().find(|v| v.UsagePage == PAGE_DESKTOP && usage_of(v) == usage && v.LinkUsage == FINGER).map(Axis::of);
        let (x, y) = (axis(X)?, axis(Y)?);
        let counter = values.iter().find(|v| v.UsagePage == PAGE_DIGITIZER && usage_of(v) == CONTACT_COUNT)?.LinkCollection;
        let mut links: Vec<u16> = values.iter().filter(|v| v.LinkUsage == FINGER).map(|v| v.LinkCollection).collect();
        links.sort_unstable();
        links.dedup();
        let usual = USUAL_WIDTH_MM / f64::from(x.steps.max(1));
        let step = x.millimetres().zip(y.millimetres()).map_or([usual; 2], |(x, y)| [x, y]);
        Some(Pad { about, links, counter, step, frames: Frames::default() })
    }

    fn data(&self) -> hid::PHIDP_PREPARSED_DATA {
        self.about.as_ptr() as hid::PHIDP_PREPARSED_DATA
    }
    fn value(&self, report: &[u8], page: u16, link: u16, usage: u16) -> Option<u32> {
        let mut out = 0;
        // SAFETY: the report is read within its length.
        let status = unsafe { hid::HidP_GetUsageValue(hid::HidP_Input, page, link, usage, &mut out, self.data(), report.as_ptr(), report.len() as u32) };
        (status == hid::HIDP_STATUS_SUCCESS).then_some(out)
    }
    /// The switches that are on in a finger's part of a report.
    fn switches(&self, report: &[u8], link: u16) -> Vec<u16> {
        let mut list = [0u16; 16];
        let mut count = list.len() as u32;
        // SAFETY: `list` has room for `count` entries. The report is only read, though the binding asks for a mutable one.
        let status =
            unsafe { hid::HidP_GetUsages(hid::HidP_Input, PAGE_DIGITIZER, link, list.as_mut_ptr(), &mut count, self.data(), report.as_ptr().cast_mut(), report.len() as u32) };
        let count = if status == hid::HIDP_STATUS_SUCCESS { count as usize } else { 0 };
        list[..count].to_vec()
    }

    /// The fingers in one report, unless others of the same moment are still to come.
    fn read(&mut self, report: &[u8]) -> Option<Vec<Finger>> {
        // Reports of another kind, such as the touchpad acting as a mouse, have no count.
        let total = self.value(report, PAGE_DIGITIZER, self.counter, CONTACT_COUNT)?;
        let slot = |&link: &u16| {
            let on = self.switches(report, link);
            let at = |usage, step| f64::from(self.value(report, PAGE_DESKTOP, link, usage).unwrap_or(0)) * step;
            let id = self.value(report, PAGE_DIGITIZER, link, CONTACT_ID).unwrap_or(0);
            Slot { finger: Finger { id, x: at(X, self.step[0]), y: at(Y, self.step[1]) }, tip: on.contains(&TIP), sure: on.contains(&CONFIDENCE) }
        };
        let slots: Vec<Slot> = self.links.iter().map(slot).collect();
        self.frames.add(total as usize, &slots)
    }
}

/// Whether the window in front is one of this process.
fn in_front() -> bool {
    let mut owner = 0;
    // SAFETY: both calls take any window, also none.
    unsafe {
        win::GetWindowThreadProcessId(win::GetForegroundWindow(), &mut owner);
        owner == GetCurrentProcessId()
    }
}

fn keys() -> Vec<TurnKey> {
    // SAFETY: the call only reads the state of a key, whose top bit says that it is down.
    KEYS.iter().filter(|k| unsafe { GetAsyncKeyState(k.0.into()) } < 0).map(|k| k.1).collect()
}

struct Watch {
    line: Line,
    pads: HashMap<usize, Option<Pad>>,
    /// Whether the view was last told of fingers.
    active: bool,
    buffer: Vec<u64>,
}

impl Watch {
    /// Tells the view of the fingers from when two or more rest on the touchpad until the last one leaves, and once more then.
    fn input(&mut self, message: LPARAM) {
        let header = size_of::<RAWINPUTHEADER>();
        let mut size = (ROOM * size_of::<u64>()) as u32;
        // SAFETY: the buffer holds `size` bytes, and `message` is the handle that came with WM_INPUT.
        let got = unsafe { GetRawInputData(message as _, RID_INPUT, self.buffer.as_mut_ptr().cast(), &mut size, header as u32) };
        if got == FAILED || (got as usize) < header + COUNTS {
            return;
        }
        // SAFETY: the buffer is aligned and starts with a whole header, of which all bits are valid.
        let (head, bytes) = unsafe { (&*self.buffer.as_ptr().cast::<RAWINPUTHEADER>(), std::slice::from_raw_parts(self.buffer.as_ptr().cast::<u8>(), got as usize)) };
        if head.dwType != RIM_TYPEHID {
            return;
        }
        let device = head.hDevice;
        let number = |at: usize| u32::from_ne_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        let (length, count) = (number(header), number(header + 4));
        let Some(pad) = self.pads.entry(device as usize).or_insert_with(|| Pad::describe(device)) else { return };
        if length == 0 {
            return;
        }
        let front = in_front();
        for report in bytes[header + COUNTS..].chunks_exact(length).take(count) {
            let Some(fingers) = pad.read(report) else { continue };
            // Behind another program the fingers have left as far as the view knows.
            let fingers = if front { fingers } else { vec![] };
            if fingers.len() < 2 && !self.active {
                continue;
            }
            self.active = !fingers.is_empty();
            let keys = keys();
            self.line.tell(move |s, _| {
                let now = s.now;
                s.viewer.camera.touchpad(&fingers, &keys, now);
            });
        }
    }
}

unsafe extern "system" fn receive(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if message == win::WM_INPUT {
        // SAFETY: `watch` put a `Watch` there that lives as long as the thread, the only one that receives messages.
        let watch = unsafe { (win::GetWindowLongPtrW(window, win::GWLP_USERDATA) as *mut Watch).as_mut() };
        if let Some(watch) = watch {
            watch.input(l);
        }
    }
    // SAFETY: passes on what Windows sent. It also wants this after WM_INPUT, to clean up.
    unsafe { win::DefWindowProcW(window, message, w, l) }
}

/// Follows the fingers on the touchpad while Facet is in front. Does nothing without a precision touchpad.
pub fn watch(line: Line) {
    std::thread::spawn(move || {
        let mut watch = Watch { line, pads: HashMap::new(), active: false, buffer: vec![0; ROOM] };
        let name: Vec<u16> = "FacetTouchpad\0".encode_utf16().collect();
        // SAFETY: the name and `watch` outlive the window, which lives until the process ends, as does this thread's loop.
        unsafe {
            let class = win::WNDCLASSW { lpfnWndProc: Some(receive), lpszClassName: name.as_ptr(), ..std::mem::zeroed() };
            win::RegisterClassW(&class);
            let window = win::CreateWindowExW(0, name.as_ptr(), null(), 0, 0, 0, 0, 0, win::HWND_MESSAGE, null_mut(), null_mut(), null());
            win::SetWindowLongPtrW(window, win::GWLP_USERDATA, (&raw mut watch) as isize);
            // A window that is never in front is only told with this flag.
            let device = RAWINPUTDEVICE { usUsagePage: PAGE_DIGITIZER, usUsage: TOUCHPAD, dwFlags: RIDEV_INPUTSINK, hwndTarget: window };
            if window.is_null() || RegisterRawInputDevices(&device, 1, size_of::<RAWINPUTDEVICE>() as u32) == 0 {
                return eprintln!("Touchpad: Windows refused to report it");
            }
            let mut message = std::mem::zeroed();
            while win::GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                win::DispatchMessageW(&message);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(id: u32, tip: bool, sure: bool) -> Slot {
        Slot { finger: Finger { id, x: 0., y: 0. }, tip, sure }
    }

    #[test]
    fn fingers_split_over_reports_come_together() {
        let mut f = Frames::default();
        assert!(f.add(3, &[slot(1, true, true), slot(2, true, true)]).is_none());
        let ids: Vec<u32> = f.add(0, &[slot(3, true, false), slot(4, true, true)]).unwrap().iter().map(|f| f.id).collect();
        assert_eq!(ids, [1, 2], "a palm is left out, and so is what the count does not cover");
        assert!(f.add(0, &[slot(5, true, true)]).is_none());
    }

    #[test]
    fn steps_become_millimetres() {
        let axis = |unit, exponent, length| Axis { unit, exponent, steps: 1000, length };
        assert_eq!(axis(0x11, 0xe, 1000).millimetres(), Some(0.1));
        assert_eq!(axis(0x13, 0xd, 4000).millimetres(), Some(0.1016));
        assert_eq!(axis(0, 0, 1000).millimetres(), None);
    }
}
