//! Loads a trace through the vendored TraceX Trace Management Library (tml/tml_library.cpp)
//! and copies everything the viewer needs into plain Rust data.
//!
//! The C library keeps its state in globals, so only one trace can be loaded at a time; a mutex
//! serialises access and the library is released again before `load` returns.

use std::ffi::{CStr, CString, c_char, c_int};
use std::path::Path;
use std::sync::Mutex;

type U32 = u32;

#[repr(C)]
struct Popularity {
    id: U32,
    count: U32,
}

unsafe extern "C" {
    fn tml_initialize(f: *mut libc::FILE, threads: *mut U32, objects: *mut U32, events: *mut U32,
                      max_ticks: *mut i64, err: *mut *mut c_char) -> c_int;
    fn tml_uninitialize() -> c_int;
    fn tml_header_info_get(id: *mut U32, mask: *mut U32, base: *mut U32, reg_start: *mut U32,
                           r1: *mut u16, name_size: *mut u16, reg_end: *mut U32, buf_start: *mut U32,
                           buf_end: *mut U32, buf_cur: *mut U32, r2: *mut U32, r3: *mut U32, r4: *mut U32) -> c_int;
    fn tml_object_get(i: U32, name: *mut *mut c_char, addr: *mut U32, p1: *mut U32, p2: *mut U32) -> c_int;
    fn tml_object_thread_get(i: U32, name: *mut *mut c_char, addr: *mut U32, p1: *mut U32, p2: *mut U32,
                             lowest: *mut U32, highest: *mut U32) -> c_int;
    fn tml_object_thread_preemption_threshold_get(i: U32, lowest: *mut U32, highest: *mut U32) -> c_int;
    fn tml_event_get(i: U32, context: *mut U32, id: *mut U32, prio: *mut U32, stamp: *mut U32,
                     i1: *mut U32, i2: *mut U32, i3: *mut U32, i4: *mut U32, ticks: *mut i64,
                     next: *mut U32, thread_index: *mut U32, inv: *mut U32, bad_inv: *mut U32) -> c_int;
    fn tml_event_preemption_threshold_get(i: U32, pt: *mut U32) -> c_int;
    fn tml_system_performance_statistics_get(cs: *mut U32, pre: *mut U32, ts: *mut U32, susp: *mut U32,
                                             res: *mut U32, ints: *mut U32, nested: *mut U32,
                                             det_inv: *mut U32, undet_inv: *mut U32) -> c_int;
    fn tml_system_filex_performance_statistics_get(a: *mut U32, b: *mut U32, c: *mut U32, d: *mut U32,
                                                   e: *mut U32, f: *mut U32, g: *mut U32, h: *mut U32,
                                                   i: *mut U32, j: *mut U32, k: *mut U32, l: *mut U32,
                                                   m: *mut U32, n: *mut U32) -> c_int;
    fn tml_system_netx_performance_statistics_get(a: *mut U32, b: *mut U32, c: *mut U32, d: *mut U32,
                                                  e: *mut U32, f: *mut U32, g: *mut U32, h: *mut U32,
                                                  i: *mut U32, j: *mut U32, k: *mut U32, l: *mut U32,
                                                  m: *mut U32, n: *mut U32, o: *mut U32, p: *mut U32,
                                                  q: *mut U32, r: *mut U32, s: *mut U32, t: *mut U32,
                                                  u: *mut U32, v: *mut U32, w: *mut U32, x: *mut U32) -> c_int;
    fn tml_thread_performance_statistics_get(i: U32, susp: *mut U32, res: *mut U32) -> c_int;
    fn tml_system_execution_profile_get(interrupt: *mut i64, idle: *mut i64) -> c_int;
    fn tml_thread_execution_profile_get(i: U32, time: *mut i64) -> c_int;
    fn tml_thread_stack_usage_get(i: U32, size: *mut U32, min_avail: *mut U32, event: *mut U32) -> c_int;
    fn tml_system_event_popularity_get(list: *mut *mut Popularity, size: *mut U32) -> c_int;
    fn tml_thread_event_popularity_get(i: U32, list: *mut *mut Popularity, size: *mut U32) -> c_int;
    fn tml_thread_total_events_get(i: U32, total: *mut U32) -> c_int;
    fn tml_thread_execution_status_get(i: U32, start: U32, end: U32, list: *mut U32, max: U32,
                                       returned: *mut U32) -> c_int;
    fn tml_raw_trace_file_dump(f: *mut libc::FILE, version: *mut c_char, input: *mut c_char,
                               dump: *mut c_char) -> c_int;
}

static TML_LOCK: Mutex<()> = Mutex::new(());

/// Context values used by ThreadX in the event context field.
pub const CTX_IDLE: u32 = 0;
pub const CTX_INTERRUPT: u32 = 0xFFFF_FFFF;
pub const CTX_INITIALIZE: u32 = 0xF0F0_F0F0;

#[derive(Clone, Debug, Default)]
pub struct Header {
    pub file_size: u64,
    pub trace_id: u32,
    pub timer_valid_mask: u32,
    pub trace_base_address: u32,
    pub object_registry_start: u32,
    pub reserved1: u16,
    pub object_name_size: u16,
    pub object_registry_end: u32,
    pub buffer_start: u32,
    pub buffer_end: u32,
    pub buffer_current: u32,
    pub reserved2: u32,
    pub reserved3: u32,
    pub reserved4: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Thread {
    pub name: String,
    pub address: u32,
    pub stack_start: u32,
    pub stack_end: u32,
    pub lowest_priority: u32,
    pub highest_priority: u32,
    pub lowest_preemption_threshold: u32,
    pub highest_preemption_threshold: u32,
    pub stack_size: u32,
    pub stack_min_available: u32,
    pub stack_min_event: u32,
    pub suspensions: u32,
    pub resumptions: u32,
    pub usage_ticks: i64,
    pub total_events: u32,
    pub popularity: Vec<(u32, u32)>,
    /// (event index, TML_THREAD_STATUS_*) pairs over the whole trace.
    pub status: Vec<(u32, u32)>,
}

#[derive(Clone, Debug, Default)]
pub struct Object {
    pub name: String,
    pub address: u32,
    pub parameter1: u32,
    pub parameter2: u32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Event {
    pub index: u32,
    pub context: u32,
    pub id: u32,
    pub priority: u32,
    pub preemption_threshold: u32,
    pub time_stamp: u32,
    pub info: [u32; 4],
    pub ticks: i64,
    pub next_context: u32,
    pub thread_index: u32,
    pub inversion_end: u32,
    pub bad_inversion_end: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Performance {
    pub context_switches: u32,
    pub preemptions: u32,
    pub time_slices: u32,
    pub suspensions: u32,
    pub resumptions: u32,
    pub interrupts: u32,
    pub nested_interrupts: u32,
    pub deterministic_inversions: u32,
    pub undeterministic_inversions: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Trace {
    pub path: std::path::PathBuf,
    pub header: Header,
    pub threads: Vec<Thread>,
    pub objects: Vec<Object>,
    pub events: Vec<Event>,
    pub max_ticks: i64,
    pub performance: Performance,
    /// FileX statistics in TraceX order (label, value).
    pub filex: Vec<(&'static str, u32)>,
    /// NetX statistics in TraceX order (label, value).
    pub netx: Vec<(&'static str, u32)>,
    pub interrupt_ticks: i64,
    pub idle_ticks: i64,
    pub initialize_ticks: i64,
    pub popularity: Vec<(u32, u32)>,
}

const FILEX_LABELS: [&str; 14] = [
    "Media opens", "Media closes", "Media aborts", "Media flushes", "Directory reads",
    "Directory writes", "Directory cache misses", "File opens", "File closes", "File bytes read",
    "File bytes written", "Logical sector reads", "Logical sector writes", "Logical sector cache misses",
];

const NETX_LABELS: [&str; 24] = [
    "ARP requests sent", "ARP responses sent", "ARP requests received", "ARP responses received",
    "Packet allocations", "Packet releases", "Empty allocations", "Invalid releases",
    "IP packets sent", "IP bytes sent", "IP packets received", "IP bytes received",
    "Pings sent", "Ping responses", "TCP client connections", "TCP server connections",
    "TCP packets sent", "TCP bytes sent", "TCP packets received", "TCP bytes received",
    "UDP packets sent", "UDP bytes sent", "UDP packets received", "UDP bytes received",
];

fn cstr(p: *const c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }
}

fn open_c(path: &Path, mode: &str) -> Result<*mut libc::FILE, String> {
    let c = CString::new(path.as_os_str().as_encoded_bytes()).map_err(|e| e.to_string())?;
    let m = CString::new(mode).unwrap();
    let f = unsafe { libc::fopen(c.as_ptr(), m.as_ptr()) };
    if f.is_null() {
        Err(format!("cannot open {}: {}", path.display(), std::io::Error::last_os_error()))
    } else {
        Ok(f)
    }
}

unsafe fn take_popularity(list: *mut Popularity, n: U32) -> Vec<(u32, u32)> {
    if list.is_null() {
        return Vec::new();
    }
    let v = unsafe { std::slice::from_raw_parts(list, n as usize) }
        .iter()
        .map(|p| (p.id, p.count))
        .collect();
    unsafe { libc::free(list.cast()) };
    v
}

/// Initialise the library on `path`, run `f`, and release the library again.
fn with_tml<R>(path: &Path, f: impl FnOnce(u32, u32, u32, i64) -> R) -> Result<R, String> {
    let _guard = TML_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let file = open_c(path, "rb")?;
    let (mut nt, mut no, mut ne, mut max) = (0u32, 0u32, 0u32, 0i64);
    let mut err: *mut c_char = std::ptr::null_mut();
    let status = unsafe { tml_initialize(file, &mut nt, &mut no, &mut ne, &mut max, &mut err) };
    unsafe { libc::fclose(file) };
    if status != 0 {
        let msg = cstr(err);
        unsafe { tml_uninitialize() };
        return Err(if msg.is_empty() {
            format!("not a valid trace file (TML error {status})")
        } else {
            format!("{} (TML error {status})", msg.trim())
        });
    }
    let r = f(nt, no, ne, max);
    unsafe { tml_uninitialize() };
    Ok(r)
}

pub fn load(path: &Path) -> Result<Trace, String> {
    let file_size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    with_tml(path, |nt, no, ne, max| unsafe {
        let mut t = Trace { path: path.to_path_buf(), max_ticks: max, ..Default::default() };

        let h = &mut t.header;
        h.file_size = file_size;
        tml_header_info_get(&mut h.trace_id, &mut h.timer_valid_mask, &mut h.trace_base_address,
                            &mut h.object_registry_start, &mut h.reserved1, &mut h.object_name_size,
                            &mut h.object_registry_end, &mut h.buffer_start, &mut h.buffer_end,
                            &mut h.buffer_current, &mut h.reserved2, &mut h.reserved3, &mut h.reserved4);

        for i in 0..no {
            let mut name: *mut c_char = std::ptr::null_mut();
            let mut o = Object::default();
            tml_object_get(i, &mut name, &mut o.address, &mut o.parameter1, &mut o.parameter2);
            o.name = cstr(name);
            t.objects.push(o);
        }

        for i in 0..nt {
            let mut name: *mut c_char = std::ptr::null_mut();
            let (mut addr, mut p1, mut p2, mut lo, mut hi) = (0, 0, 0, 0, 0);
            tml_object_thread_get(i, &mut name, &mut addr, &mut p1, &mut p2, &mut lo, &mut hi);
            let mut th = Thread {
                name: cstr(name),
                address: addr,
                stack_start: p1,
                // Same as TraceX: the registry holds the stack size, the GUI shows start + size.
                stack_end: p1.wrapping_add(p2),
                lowest_priority: lo,
                highest_priority: hi,
                ..Default::default()
            };
            tml_object_thread_preemption_threshold_get(i, &mut th.lowest_preemption_threshold,
                                                       &mut th.highest_preemption_threshold);
            tml_thread_stack_usage_get(i, &mut th.stack_size, &mut th.stack_min_available, &mut th.stack_min_event);
            tml_thread_performance_statistics_get(i, &mut th.suspensions, &mut th.resumptions);
            tml_thread_execution_profile_get(i, &mut th.usage_ticks);
            tml_thread_total_events_get(i, &mut th.total_events);
            let (mut list, mut n): (*mut Popularity, U32) = (std::ptr::null_mut(), 0);
            if tml_thread_event_popularity_get(i, &mut list, &mut n) == 0 {
                th.popularity = take_popularity(list, n);
            }
            t.threads.push(th);
        }

        t.events.reserve(ne as usize);
        for i in 0..ne {
            let mut e = Event { index: i, ..Default::default() };
            let [i1, i2, i3, i4] = &mut e.info;
            tml_event_get(i, &mut e.context, &mut e.id, &mut e.priority, &mut e.time_stamp, i1, i2, i3, i4,
                          &mut e.ticks, &mut e.next_context, &mut e.thread_index, &mut e.inversion_end,
                          &mut e.bad_inversion_end);
            e.preemption_threshold = 0xFFFF_FFFF;
            tml_event_preemption_threshold_get(i, &mut e.preemption_threshold);
            t.events.push(e);
        }

        // Thread ready/suspended status over the whole trace (pairs of event index, status).
        if ne > 0 {
            let max_pairs = ne.saturating_mul(2).max(4);
            let mut buf = vec![0u32; max_pairs as usize * 2];
            for (i, th) in t.threads.iter_mut().enumerate() {
                let mut got = 0u32;
                if tml_thread_execution_status_get(i as u32, 0, ne - 1, buf.as_mut_ptr(), max_pairs, &mut got) == 0 {
                    let got = got.min(max_pairs) as usize;
                    th.status = (0..got).map(|k| (buf[2 * k], buf[2 * k + 1])).collect();
                }
            }
        }

        let p = &mut t.performance;
        tml_system_performance_statistics_get(&mut p.context_switches, &mut p.preemptions, &mut p.time_slices,
                                              &mut p.suspensions, &mut p.resumptions, &mut p.interrupts,
                                              &mut p.nested_interrupts, &mut p.deterministic_inversions,
                                              &mut p.undeterministic_inversions);

        let mut fx = [0u32; 14];
        let [a, b, c, d, e, f, g, h2, i, j, k, l, m, n] = &mut fx;
        tml_system_filex_performance_statistics_get(a, b, c, d, e, f, g, h2, i, j, k, l, m, n);
        t.filex = FILEX_LABELS.iter().copied().zip(fx).collect();

        let mut nx = [0u32; 24];
        let [a, b, c, d, e, f, g, h2, i, j, k, l, m, n, o, p2, q, r, s, tt, u, v, w, x] = &mut nx;
        tml_system_netx_performance_statistics_get(a, b, c, d, e, f, g, h2, i, j, k, l, m, n, o, p2, q, r, s,
                                                   tt, u, v, w, x);
        t.netx = NETX_LABELS.iter().copied().zip(nx).collect();

        tml_system_execution_profile_get(&mut t.interrupt_ticks, &mut t.idle_ticks);
        // TraceX: initialisation time = total - (threads + interrupt + idle).
        let threads_total: i64 = t.threads.iter().map(|th| th.usage_ticks).sum();
        t.initialize_ticks = (t.max_ticks - threads_total - t.interrupt_ticks - t.idle_ticks).max(0);

        let (mut list, mut n): (*mut Popularity, U32) = (std::ptr::null_mut(), 0);
        if tml_system_event_popularity_get(&mut list, &mut n) == 0 {
            t.popularity = take_popularity(list, n);
        }
        t
    })
}

/// Write TraceX's raw text dump of the trace (same as "File > Dump raw trace" in TraceX).
pub fn raw_dump(trace_path: &Path, out: &Path) -> Result<(), String> {
    with_tml(trace_path, |_, _, _, _| -> Result<(), String> {
        let f = open_c(out, "w")?;
        let version = CString::new(concat!("tracex-linux ", env!("CARGO_PKG_VERSION"))).unwrap();
        let input = CString::new(trace_path.to_string_lossy().as_bytes()).unwrap_or_default();
        let dump = CString::new(out.to_string_lossy().as_bytes()).unwrap_or_default();
        let st = unsafe {
            tml_raw_trace_file_dump(f, version.as_ptr() as *mut c_char, input.as_ptr() as *mut c_char,
                                    dump.as_ptr() as *mut c_char)
        };
        unsafe { libc::fclose(f) };
        if st == 0 { Ok(()) } else { Err(format!("dump failed (TML error {st})")) }
    })?
}
