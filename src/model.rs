//! A loaded trace plus everything derived from it for display: lanes (rows), the lane of each
//! event and of the context that runs after it, and the priority-inversion regions.

use crate::events::Names;
use crate::tml::{CTX_IDLE, CTX_INITIALIZE, CTX_INTERRUPT, Thread, Trace};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sort {
    CreationOrder,
    Alphabetic,
    ExecutionTime,
    LowestPriority,
    HighestPriority,
    MostEvents,
    LeastEvents,
}

impl Sort {
    pub const ALL: [Sort; 7] = [
        Sort::CreationOrder,
        Sort::Alphabetic,
        Sort::ExecutionTime,
        Sort::LowestPriority,
        Sort::HighestPriority,
        Sort::MostEvents,
        Sort::LeastEvents,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Sort::CreationOrder => "Creation order",
            Sort::Alphabetic => "Name",
            Sort::ExecutionTime => "Execution time",
            Sort::LowestPriority => "Lowest priority",
            Sort::HighestPriority => "Highest priority",
            Sort::MostEvents => "Most events",
            Sort::LeastEvents => "Fewest events",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaneKind {
    Interrupt,
    InitIdle,
    Thread(usize),
}

#[derive(Clone, Debug)]
pub struct Lane {
    pub kind: LaneKind,
    pub address: u32,
    pub name: String,
}

#[derive(Clone, Copy, Debug)]
pub struct Inversion {
    pub start: usize,
    pub end: usize,
    pub bad: bool,
}

pub struct Loaded {
    pub t: Trace,
    pub names: Names,
    pub lanes: Vec<Lane>,
    /// Lane of each event's context, -1 if the context is unknown.
    pub ev_lane: Vec<i32>,
    /// Lane of the context that runs after each event.
    pub ev_next_lane: Vec<i32>,
    pub inversions: Vec<Inversion>,
    lane_of_addr: HashMap<u32, usize>,
}

impl Loaded {
    pub fn new(t: Trace, sort: Sort) -> Self {
        let names = Names::new(&t);
        let inversions = t
            .events
            .iter()
            .enumerate()
            .flat_map(|(i, e)| {
                let mut v = Vec::new();
                if e.inversion_end > 0 && (e.inversion_end as usize) < t.events.len() {
                    v.push(Inversion { start: i, end: e.inversion_end as usize, bad: false });
                }
                if e.bad_inversion_end > 0 && (e.bad_inversion_end as usize) < t.events.len() {
                    v.push(Inversion { start: i, end: e.bad_inversion_end as usize, bad: true });
                }
                v
            })
            .collect();
        let mut l = Loaded {
            t,
            names,
            lanes: Vec::new(),
            ev_lane: Vec::new(),
            ev_next_lane: Vec::new(),
            inversions,
            lane_of_addr: HashMap::new(),
        };
        l.sort(sort);
        l
    }

    /// Rebuild the lanes in the given order. Interrupt and Initialize/Idle always come first.
    pub fn sort(&mut self, sort: Sort) {
        let mut idx: Vec<usize> = (0..self.t.threads.len()).collect();
        let th = &self.t.threads;
        let prio = |p: u32| if p == u32::MAX { u32::MAX } else { p };
        match sort {
            Sort::CreationOrder => {}
            Sort::Alphabetic => idx.sort_by(|&a, &b| th[a].name.to_lowercase().cmp(&th[b].name.to_lowercase())),
            Sort::ExecutionTime => idx.sort_by(|&a, &b| th[b].usage_ticks.cmp(&th[a].usage_ticks)),
            Sort::LowestPriority => idx.sort_by_key(|&a| std::cmp::Reverse(lowest(&th[a]))),
            Sort::HighestPriority => idx.sort_by_key(|&a| prio(th[a].highest_priority)),
            Sort::MostEvents => idx.sort_by(|&a, &b| th[b].total_events.cmp(&th[a].total_events)),
            Sort::LeastEvents => idx.sort_by_key(|&a| th[a].total_events),
        }
        self.lanes = vec![
            Lane { kind: LaneKind::Interrupt, address: CTX_INTERRUPT, name: "Interrupt".into() },
            Lane { kind: LaneKind::InitIdle, address: CTX_INITIALIZE, name: "Initialize/Idle".into() },
        ];
        for i in idx {
            self.lanes.push(Lane { kind: LaneKind::Thread(i), address: th[i].address, name: th[i].name.clone() });
        }
        self.lane_of_addr.clear();
        for (k, lane) in self.lanes.iter().enumerate() {
            self.lane_of_addr.entry(lane.address).or_insert(k);
        }
        self.ev_lane = self.t.events.iter().map(|e| self.lane_of(e.context)).collect();
        self.ev_next_lane = self.t.events.iter().map(|e| self.lane_of(e.next_context)).collect();
    }

    /// TraceX FindThreadIndex / FindNextContextIndex: idle (0) is shown on the Initialize/Idle lane.
    pub fn lane_of(&self, ctx: u32) -> i32 {
        match ctx {
            CTX_IDLE | CTX_INITIALIZE => 1,
            CTX_INTERRUPT => 0,
            a => self.lane_of_addr.get(&a).map(|&k| k as i32).unwrap_or(-1),
        }
    }

    pub fn thread_of_lane(&self, lane: usize) -> Option<&Thread> {
        match self.lanes.get(lane)?.kind {
            LaneKind::Thread(i) => self.t.threads.get(i),
            _ => None,
        }
    }

    pub fn len(&self) -> usize {
        self.t.events.len()
    }

    /// Index of the first event with ticks >= `ticks`.
    pub fn first_at_or_after(&self, ticks: f64) -> usize {
        self.t.events.partition_point(|e| (e.ticks as f64) < ticks)
    }

    pub fn ticks(&self, i: usize) -> i64 {
        self.t.events.get(i).map(|e| e.ticks).unwrap_or(self.t.max_ticks)
    }

    /// Next/previous event (from `from`, exclusive) that matches `pred`.
    pub fn find(&self, from: usize, forward: bool, pred: impl Fn(usize) -> bool) -> Option<usize> {
        if forward {
            (from + 1..self.len()).find(|&i| pred(i))
        } else {
            (0..from.min(self.len())).rev().find(|&i| pred(i))
        }
    }

    /// Execution time of a lane in ticks (Interrupt, Initialize + Idle, or a thread).
    pub fn lane_usage(&self, lane: usize) -> i64 {
        match self.lanes[lane].kind {
            LaneKind::Interrupt => self.t.interrupt_ticks,
            LaneKind::InitIdle => self.t.initialize_ticks + self.t.idle_ticks,
            LaneKind::Thread(i) => self.t.threads[i].usage_ticks,
        }
    }

    pub fn percent(&self, ticks: i64) -> f64 {
        if self.t.max_ticks > 0 { 100.0 * ticks as f64 / self.t.max_ticks as f64 } else { 0.0 }
    }
}

fn lowest(t: &Thread) -> u32 {
    if t.lowest_priority == u32::MAX { 0 } else { t.lowest_priority }
}

/// Text block shown for a thread (TraceX GetThreadDetailString).
pub fn thread_details(l: &Loaded, lane: usize, fmt_ticks: &dyn Fn(i64) -> String) -> Vec<(String, String)> {
    let mut v = Vec::new();
    let usage = l.lane_usage(lane);
    let lane_info = &l.lanes[lane];
    match lane_info.kind {
        LaneKind::Interrupt => v.push(("Thread ID".into(), "Interrupt".into())),
        LaneKind::InitIdle => v.push(("Thread ID".into(), "Initialize/Idle".into())),
        LaneKind::Thread(_) => v.push(("Thread ID".into(), format!("0x{:08X}", lane_info.address))),
    }
    v.push(("Thread name".into(), lane_info.name.clone()));
    if let Some(th) = l.thread_of_lane(lane) {
        v.push(("Stack start".into(), format!("0x{:08X}", th.stack_start)));
        v.push(("Stack end".into(), format!("0x{:08X}", th.stack_end)));
        v.push(("Stack size".into(), th.stack_size.to_string()));
        let used = if th.stack_size > 0 {
            100.0 * (th.stack_size - th.stack_min_available.min(th.stack_size)) as f64 / th.stack_size as f64
        } else {
            0.0
        };
        v.push(("Stack used".into(), format!("{used:.2}%")));
    }
    v.push(("Execution time".into(), format!("{:.2}% ({})", l.percent(usage), fmt_ticks(usage))));
    if let Some(th) = l.thread_of_lane(lane) {
        v.push(("Suspensions".into(), th.suspensions.to_string()));
        v.push(("Resumptions".into(), th.resumptions.to_string()));
        v.push(("Events".into(), th.total_events.to_string()));
        if th.highest_priority == u32::MAX && th.lowest_priority == u32::MAX {
            v.push(("Priority".into(), "unknown".into()));
        } else {
            v.push(("Highest priority".into(), th.highest_priority.to_string()));
            v.push(("Lowest priority".into(), th.lowest_priority.to_string()));
        }
        if th.highest_preemption_threshold != u32::MAX {
            v.push(("Preemption threshold".into(),
                    format!("{}..{}", th.highest_preemption_threshold, th.lowest_preemption_threshold)));
        }
    }
    v
}
