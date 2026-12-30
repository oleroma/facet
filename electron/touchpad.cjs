// Reads finger positions straight from a precision touchpad. Chromium turns two fingers into either
// scrolling or pinching, never both at once, so the page gets the fingers themselves.
const WM_INPUT = 0x00ff
const RID_INPUT = 0x10000003
const RIDI_PREPARSEDDATA = 0x20000005
const RIM_TYPEHID = 2
const FAILED = 0xffffffff
/** Sizes in 64-bit Windows: RAWINPUTHEADER, the two counts before a HID report, and one RAWINPUTDEVICE. */
const HEADER_BYTES = 24, REPORTS_AT = HEADER_BYTES + 8, DEVICE_BYTES = 16
const HIDP_INPUT = 0, HIDP_SUCCESS = 0x00110000
const HIDP_CAPS_BYTES = 64, HIDP_VALUE_CAPS_BYTES = 72
const PAGE_DESKTOP = 0x01, PAGE_DIGITIZER = 0x0d
const TOUCHPAD = 0x05, FINGER = 0x22, TIP = 0x42, CONFIDENCE = 0x47, CONTACT_ID = 0x51, CONTACT_COUNT = 0x54, X = 0x30, Y = 0x31
const UNIT_CM = 0x11, UNIT_INCH = 0x13
/** Used when a touchpad does not say how big it is. */
const USUAL_WIDTH_MM = 105
const KEYS = { shift: 0x10, ctrl: 0x11, alt: 0x12 }

/** Puts together the fingers of one moment, which some touchpads split over several reports. */
class Frames {
  need = 0
  got = []
  /** Returns the fingers on the pad once all are in, else null. Only the first report has a count. */
  add(count, slots) {
    if (count > 0) { this.need = count; this.got = [] }
    if (!this.need) return null
    this.got.push(...slots.slice(0, this.need - this.got.length))
    if (this.got.length < this.need) return null
    this.need = 0
    // A palm is reported without confidence.
    return this.got.filter((f) => f.tip && f.sure).map(({ id, x, y }) => ({ id, x, y }))
  }
}

/** Millimetres per step of an axis, from its HID unit, or null when it has none. */
function millimetres({ unit, exponent, logical, physical }) {
  const size = unit === UNIT_CM ? 10 : unit === UNIT_INCH ? 25.4 : 0
  if (!size || physical <= 0 || logical <= 0) return null
  // The exponent is a signed number of four bits.
  const e = exponent & 0xf
  return (physical * 10 ** (e > 7 ? e - 16 : e) * size) / logical
}

function open() {
  const koffi = require('koffi')
  const user = koffi.load('user32.dll'), hid = koffi.load('hid.dll')
  return {
    register: user.func('bool __stdcall RegisterRawInputDevices(void *devices, uint32_t count, uint32_t size)'),
    input: user.func('uint32_t __stdcall GetRawInputData(uintptr_t input, uint32_t command, void *data, void *size, uint32_t header)'),
    device: user.func('uint32_t __stdcall GetRawInputDeviceInfoW(uintptr_t device, uint32_t command, void *data, void *size)'),
    key: user.func('int16_t __stdcall GetAsyncKeyState(int key)'),
    caps: hid.func('uint32_t __stdcall HidP_GetCaps(void *about, void *caps)'),
    valueCaps: hid.func('uint32_t __stdcall HidP_GetValueCaps(int type, void *caps, void *count, void *about)'),
    value: hid.func('uint32_t __stdcall HidP_GetUsageValue(int type, uint16_t page, uint16_t link, uint16_t usage, void *value, void *about, void *report, uint32_t length)'),
    usages: hid.func('uint32_t __stdcall HidP_GetUsages(int type, uint16_t page, uint16_t link, void *list, void *count, void *about, void *report, uint32_t length)'),
  }
}

const number = (n) => { const b = Buffer.alloc(4); b.writeUInt32LE(n); return b }

/** What a touchpad's reports look like: its finger collections and the size of its steps. */
function describe(api, device) {
  const size = number(0)
  api.device(device, RIDI_PREPARSEDDATA, null, size)
  const about = Buffer.alloc(size.readUInt32LE())
  if (!about.length || api.device(device, RIDI_PREPARSEDDATA, about, size) === FAILED) return null
  const caps = Buffer.alloc(HIDP_CAPS_BYTES)
  if (api.caps(about, caps) !== HIDP_SUCCESS || caps.readUInt16LE(0) !== TOUCHPAD || caps.readUInt16LE(2) !== PAGE_DIGITIZER) return null
  const total = caps.readUInt16LE(48), count = Buffer.alloc(2), list = Buffer.alloc(total * HIDP_VALUE_CAPS_BYTES)
  count.writeUInt16LE(total)
  if (!total || api.valueCaps(HIDP_INPUT, list, count, about) !== HIDP_SUCCESS) return null
  const values = Array.from({ length: count.readUInt16LE() }, (_, i) => {
    const c = list.subarray(i * HIDP_VALUE_CAPS_BYTES)
    return {
      page: c.readUInt16LE(0), link: c.readUInt16LE(6), linkUsage: c.readUInt16LE(8), usage: c.readUInt16LE(56),
      exponent: c.readUInt32LE(32), unit: c.readUInt32LE(36), logical: c.readInt32LE(44) - c.readInt32LE(40), physical: c.readInt32LE(52) - c.readInt32LE(48),
    }
  })
  const axis = (usage) => values.find((v) => v.page === PAGE_DESKTOP && v.usage === usage && v.linkUsage === FINGER)
  const x = axis(X), y = axis(Y)
  const counter = values.find((v) => v.page === PAGE_DIGITIZER && v.usage === CONTACT_COUNT)
  if (!x || !y || !counter) return null
  const links = [...new Set(values.filter((v) => v.linkUsage === FINGER).map((v) => v.link))].sort((a, b) => a - b)
  const usual = USUAL_WIDTH_MM / Math.max(1, x.logical)
  const mx = millimetres(x), my = millimetres(y)
  return { about, links, counter: counter.link, mx: mx && my ? mx : usual, my: mx && my ? my : usual, frames: new Frames() }
}

/** The fingers in one report, or null while others of the same moment are still to come. */
function readReport(api, pad, report) {
  const out = number(0), list = Buffer.alloc(32), count = number(0)
  const value = (page, link, usage) => (api.value(HIDP_INPUT, page, link, usage, out, pad.about, report, report.length) === HIDP_SUCCESS ? out.readUInt32LE() : null)
  const total = value(PAGE_DIGITIZER, pad.counter, CONTACT_COUNT)
  // Reports of another kind, such as the touchpad acting as a mouse, have no count.
  if (total === null) return null
  const slots = pad.links.map((link) => {
    count.writeUInt32LE(list.length / 2)
    const ok = api.usages(HIDP_INPUT, PAGE_DIGITIZER, link, list, count, pad.about, report, report.length) === HIDP_SUCCESS
    const on = ok ? Array.from({ length: count.readUInt32LE() }, (_, i) => list.readUInt16LE(i * 2)) : []
    return { id: value(PAGE_DIGITIZER, link, CONTACT_ID) ?? 0, tip: on.includes(TIP), sure: on.includes(CONFIDENCE), x: (value(PAGE_DESKTOP, link, X) ?? 0) * pad.mx, y: (value(PAGE_DESKTOP, link, Y) ?? 0) * pad.my }
  })
  return pad.frames.add(total, slots)
}

let api
/**
 * Calls `on(fingers, keys)` from when two or more fingers rest on the touchpad until the last one leaves,
 * and once more then, while `win` has the focus. Positions are in millimetres. Does nothing without a precision touchpad.
 */
function watch(win, on) {
  if (process.platform !== 'win32') return
  const give = (e) => { console.error('Touchpad:', e); api = null }
  if (api === undefined) { try { api = open() } catch (e) { give(e) } }
  if (!api) return

  const register = () => {
    if (!api) return
    const d = Buffer.alloc(DEVICE_BYTES)
    d.writeUInt16LE(PAGE_DIGITIZER, 0); d.writeUInt16LE(TOUCHPAD, 2)
    win.getNativeWindowHandle().copy(d, 8, 0, 8)
    try { if (!api.register(d, 1, DEVICE_BYTES)) console.error('Touchpad: Windows refused to report it') } catch (e) { give(e) }
  }
  // Windows reports a touchpad to one window of a program, so the focused one takes it over. A hidden
  // spare window must not.
  win.on('focus', register)
  if (win.isFocused()) register()

  const pads = new Map(), data = Buffer.alloc(16384), size = number(0)
  let active = false
  win.hookWindowMessage(WM_INPUT, (_w, l) => {
    if (!api) return
    try {
      size.writeUInt32LE(data.length)
      const got = api.input(l.readBigUInt64LE(), RID_INPUT, data, size, HEADER_BYTES)
      if (got === FAILED || got < REPORTS_AT || data.readUInt32LE(0) !== RIM_TYPEHID) return
      const device = data.readBigUInt64LE(8)
      if (!pads.has(device)) pads.set(device, describe(api, device))
      const pad = pads.get(device)
      if (!pad) return
      const length = data.readUInt32LE(HEADER_BYTES), reports = data.readUInt32LE(HEADER_BYTES + 4)
      for (let i = 0; i < reports; i++) {
        const fingers = readReport(api, pad, data.subarray(REPORTS_AT + i * length, REPORTS_AT + (i + 1) * length))
        if (!fingers || (fingers.length < 2 && !active)) continue
        active = fingers.length > 0
        on(fingers, Object.keys(KEYS).filter((k) => api.key(KEYS[k]) & 0x8000))
      }
    } catch (e) { give(e) }
  })
}

module.exports = { watch, Frames, millimetres, open, describe }
