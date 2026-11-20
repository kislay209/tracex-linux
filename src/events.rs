//! Event descriptions (generated table) and the decoding of event parameters,
//! following TraceX's Event.cs / TraceFileInfo.cs.

use crate::event_table::{EVENTS, INFO_CAPTIONS, INFO_FMT};
use crate::tml::{CTX_IDLE, CTX_INITIALIZE, CTX_INTERRUPT, Event, Trace};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug)]
pub struct EventInfo {
    pub id: u32,
    pub constant: &'static str,
    pub caption: &'static str,
    pub bg: [u8; 3],
    pub bg2: [u8; 3],
    pub fg: [u8; 3],
    pub fg2: [u8; 3],
    pub name: &'static str,
    pub info: [usize; 4],
}

/// How a parameter value is decoded for display.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fmt {
    Plain,
    Object,
    State,
    Wait,
    Inherit,
    AutoActivate,
    UxError,
    GetOption,
    Attributes,
    OpenType,
    SocketState,
    PacketStatus,
    Ip,
    PacketType,
    Status,
}

/// Fallback description for ids not in the table (user events, id >= 4096 in ThreadX).
pub static USER_EVENT: EventInfo = EventInfo {
    id: 0,
    constant: "TX_TRACE_USER_EVENT",
    caption: "UE",
    bg: [255, 255, 0],
    bg2: [0, 0, 0],
    fg: [0, 0, 0],
    fg2: [0, 0, 0],
    name: "User Event",
    info: [0, 0, 0, 0],
};

pub fn lookup(id: u32) -> Option<&'static EventInfo> {
    EVENTS.binary_search_by_key(&id, |e| e.id).ok().map(|i| &EVENTS[i])
}

pub fn info_or_user(id: u32) -> &'static EventInfo {
    lookup(id).unwrap_or(&USER_EVENT)
}

pub fn all() -> &'static [EventInfo] {
    &EVENTS
}

/// Name lookup for addresses (objects and threads), built once per trace.
pub struct Names {
    map: HashMap<u32, String>,
}

impl Names {
    pub fn new(t: &Trace) -> Self {
        let mut map = HashMap::new();
        for o in &t.objects {
            map.entry(o.address).or_insert_with(|| o.name.clone());
        }
        for th in &t.threads {
            map.entry(th.address).or_insert_with(|| th.name.clone());
        }
        Names { map }
    }

    pub fn object(&self, v: u32) -> Option<String> {
        if let Some(n) = self.map.get(&v) {
            return Some(n.clone());
        }
        match v {
            CTX_INTERRUPT => Some("Interrupt".into()),
            CTX_INITIALIZE => Some("Initialize".into()),
            CTX_IDLE => Some("Idle".into()),
            _ => None,
        }
    }

    pub fn context(&self, ctx: u32) -> String {
        match ctx {
            CTX_INTERRUPT => "Interrupt".into(),
            CTX_INITIALIZE => "Initialize".into(),
            CTX_IDLE => "Idle".into(),
            a => self.map.get(&a).cloned().unwrap_or_else(|| format!("0x{a:08X}")),
        }
    }
}

fn state(v: u32) -> Option<&'static str> {
    Some(match v {
        0x00 => "READY",
        0x01 => "COMPLETE",
        0x02 => "TERMINATE",
        0x03 => "SUSPEND",
        0x04 => "SLEEP",
        0x05 => "QUEUE SUSPEND",
        0x06 => "SEMAPHORE SUSPEND",
        0x07 => "EVENT FLAG SUSPEND",
        0x08 => "BLOCK MEMORY SUSPEND",
        0x09 => "BYTE MEMORY SUSPEND",
        0x0C => "NETX SUSPEND",
        0x0D => "MUTEX SUSPEND",
        _ => return None,
    })
}

fn socket_state(v: u32) -> Option<&'static str> {
    Some(match v {
        0x01 => "CLOSED",
        0x02 => "LISTEN",
        0x03 => "SYN SENT",
        0x04 => "SYN RECEIVED",
        0x05 => "ESTABLISHED",
        0x06 => "CLOSE WAIT",
        0x07 => "FIN WAIT 1",
        0x08 => "FIN WAIT 2",
        0x09 => "CLOSING",
        0x0A => "TIMED WAIT",
        0x0B => "LAST ACK",
        _ => return None,
    })
}

fn ux_error(v: u32) -> Option<&'static str> {
    Some(match v {
        0xFF => "UX_ERROR",
        0x11 => "UX_TOO_MANY_DEVICES",
        0x12 => "UX_MEMORY_INSUFFICIENT",
        0x13 => "UX_NO_TD_AVAILABLE",
        0x14 => "UX_NO_ED_AVAILABLE",
        0x15 => "UX_SEMAPHORE_ERROR",
        0x16 => "UX_THREAD_ERROR",
        0x17 => "UX_MUTEX_ERROR",
        0x18 => "UX_EVENT_ERROR",
        0x19 => "UX_MEMORY_CORRUPTED",
        0x1a => "UX_MEMORY_ARRAY_FULL",
        0x21 => "UX_TRANSFER_STALLED",
        0x22 => "UX_TRANSFER_NO_ANSWER",
        0x23 => "UX_TRANSFER_ERROR",
        0x24 => "UX_TRANSFER_MISSED_FRAME",
        0x25 => "UX_TRANSFER_NOT_READY",
        0x26 => "UX_TRANSFER_BUS_RESET",
        0x27 => "UX_TRANSFER_BUFFER_OVERFLOW",
        0x28 => "UX_TRANSFER_APPLICATION_RESET",
        0x31 => "UX_PORT_RESET_FAILED",
        0x32 => "UX_CONTROLLER_INIT_FAILED",
        0x41 => "UX_NO_BANDWIDTH_AVAILABLE",
        0x42 => "UX_DESCRIPTOR_CORRUPTED",
        0x43 => "UX_OVER_CURRENT_CONDITION",
        0x44 => "UX_DEVICE_ENUMERATION_FAILURE",
        0x50 => "UX_DEVICE_HANDLE_UNKNOWN",
        0x51 => "UX_CONFIGURATION_HANDLE_UNKNOWN",
        0x52 => "UX_INTERFACE_HANDLE_UNKNOWN",
        0x53 => "UX_ENDPOINT_HANDLE_UNKNOWN",
        0x54 => "UX_FUNCTION_NOT_SUPPORTED",
        0x55 => "UX_CONTROLLER_UNKNOWN",
        0x56 => "UX_PORT_INDEX_UNKNOWN",
        0x57 => "UX_NO_CLASS_MATCH",
        0x58 => "UX_HOST_CLASS_ALREADY_INSTALLED",
        0x59 => "UX_HOST_CLASS_UNKNOWN",
        0x5a => "UX_CONNECTION_INCOMPATIBLE",
        0x5b => "UX_HOST_CLASS_INSTANCE_UNKNOWN",
        0x5c => "UX_TRANSFER_TIMEOUT",
        0x5d => "UX_BUFFER_OVERFLOW",
        0x5e => "UX_NO_ALTERNATE_SETTING",
        0x5f => "UX_NO_DEVICE_CONNECTED",
        0x60 => "UX_HOST_CLASS_PROTOCOL_ERROR",
        0x61 => "UX_HOST_CLASS_MEMORY_ERROR",
        0x62 => "UX_HOST_CLASS_MEDIA_NOT_SUPPORTED",
        0x70 => "UX_HOST_CLASS_HID_REPORT_OVERFLOW",
        0x71 => "UX_HOST_CLASS_HID_USAGE_OVERFLOW",
        0x72 => "UX_HOST_CLASS_HID_TAG_UNSUPPORTED",
        0x73 => "UX_HOST_CLASS_HID_PUSH_OVERFLOW",
        0x74 => "UX_HOST_CLASS_HID_POP_UNDERFLOW",
        0x75 => "UX_HOST_CLASS_HID_COLLECTION_OVERFLOW",
        0x76 => "UX_HOST_CLASS_HID_COLLECTION_UNDERFLOW",
        0x77 => "UX_HOST_CLASS_HID_MIN_MAX_ERROR",
        0x78 => "UX_HOST_CLASS_HID_DELIMITER_ERROR",
        0x79 => "UX_HOST_CLASS_HID_REPORT_ERROR",
        0x7a => "UX_HOST_CLASS_HID_PERIODIC_REPORT_ERROR",
        0x7b => "UX_HOST_CLASS_HID_UNKNOWN",
        0x80 => "UX_HOST_CLASS_AUDIO_WRONG_TYPE",
        0x81 => "UX_HOST_CLASS_AUDIO_WRONG_INTERFACE",
        _ => return None,
    })
}

/// Join the names of the bits set in `v` ("A | B"); None when no known bit is set.
fn flags(v: u32, names: &[(u32, &str)]) -> Option<String> {
    let set: Vec<&str> = names.iter().filter(|(b, _)| v & b != 0).map(|(_, n)| *n).collect();
    if set.is_empty() { None } else { Some(set.join(" | ")) }
}

/// Decoded suffix for a parameter value, e.g. "Thread 1" or "TX_WAIT_FOREVER".
pub fn decode(fmt: Fmt, v: u32, names: &Names) -> Option<String> {
    match fmt {
        Fmt::Plain => None,
        Fmt::Object => names.object(v),
        Fmt::State => state(v).map(Into::into),
        Fmt::Wait => match v {
            0 => Some("TX_NO_WAIT".into()),
            0xFFFF_FFFF => Some("TX_WAIT_FOREVER".into()),
            _ => None,
        },
        Fmt::Inherit => match v {
            1 => Some("TX_INHERIT".into()),
            0 => Some("TX_NO_INHERIT".into()),
            _ => None,
        },
        Fmt::AutoActivate => match v {
            1 => Some("TX_AUTO_ACTIVATE".into()),
            0 => Some("TX_NO_ACTIVATE".into()),
            _ => None,
        },
        Fmt::UxError => ux_error(v).map(Into::into),
        Fmt::GetOption => match v {
            0 => Some("TX_OR".into()),
            1 => Some("TX_OR_CLEAR".into()),
            2 => Some("TX_AND".into()),
            3 => Some("TX_AND_CLEAR".into()),
            _ => None,
        },
        // TraceX's own decoding of these two is broken (it always prints the first entry);
        // here the individual bits are decoded.
        Fmt::Attributes => flags(v, &[(0x01, "READ ONLY"), (0x02, "HIDDEN"), (0x04, "SYSTEM"),
                                      (0x08, "VOLUME"), (0x10, "DIRECTORY"), (0x20, "ARCHIVE")]),
        Fmt::Status => flags(v, &[(0x01, "INITIALIZED"), (0x02, "ADDRESS RESOLVED"), (0x04, "LINK ENABLED"),
                                  (0x08, "ARP ENABLED"), (0x10, "UDP ENABLED"), (0x20, "TCP ENABLED"),
                                  (0x40, "IGMP ENABLED"), (0x80, "RARP ENABLED")]),
        Fmt::OpenType => match v {
            1 => Some("READ".into()),
            2 => Some("WRITE".into()),
            3 => Some("FAST READ".into()),
            _ => None,
        },
        Fmt::SocketState => socket_state(v).map(Into::into),
        Fmt::PacketStatus => Some(match v {
            0xFFFF_FFFF => "FREE".into(),
            0xAAAA_AAAA => "ALLOCATED".into(),
            _ => "QUEUED".into(),
        }),
        Fmt::Ip => Some(format!("{}.{}.{}.{}", v >> 24, (v >> 16) & 0xFF, (v >> 8) & 0xFF, v & 0xFF)),
        Fmt::PacketType => match v {
            36 => Some("IP Packet".into()),
            44 => Some("UDP Packet".into()),
            56 => Some("TCP Packet".into()),
            0 => Some("Receive Packet".into()),
            _ => None,
        },
    }
}

/// The four parameters of an event as (caption, value text).
pub fn parameters(e: &Event, names: &Names) -> Vec<(String, String)> {
    match lookup(e.id) {
        Some(info) => (0..4)
            .filter(|&k| info.info[k] != 0)
            .map(|k| {
                let ty = info.info[k];
                let v = e.info[k];
                let mut s = format!("0x{v:08X}");
                if let Some(d) = decode(INFO_FMT[ty], v, names) {
                    s.push_str(&format!(" ({d})"));
                }
                (INFO_CAPTIONS[ty].to_string(), s)
            })
            .collect(),
        None => (0..4).map(|k| (format!("Info {}", k + 1), format!("0x{:08X}", e.info[k]))).collect(),
    }
}

/// Display name of an event type, "Name (id)" like TraceX.
pub fn type_name(id: u32) -> String {
    format!("{} ({id})", info_or_user(id).name)
}

/// Lane caption of a parameter, for the event-type legend.
pub fn param_caption(ty: usize) -> &'static str {
    INFO_CAPTIONS.get(ty).copied().unwrap_or("")
}
