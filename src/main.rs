mod app;
mod event_table;
mod events;
mod model;
mod tml;
mod view;

use std::path::PathBuf;

const USAGE: &str = "\
tracex-linux - viewer for ThreadX TraceX trace files (.trx, Intel HEX, S-record)

usage:
  tracex-linux [FILE]                 open the viewer (optionally with a trace)
  tracex-linux --summary FILE         print a summary of the trace and exit
  tracex-linux --events FILE [N]      print the first N events (default 50) and exit
  tracex-linux --dump FILE OUT.txt    write TraceX's raw text dump of the trace and exit
";

fn summary(t: &tml::Trace) {
    let h = &t.header;
    println!("file            {}", t.path.display());
    println!("trace id        0x{:08X}  timer mask 0x{:08X}", h.trace_id, h.timer_valid_mask);
    println!("buffer          0x{:08X}..0x{:08X} current 0x{:08X}", h.buffer_start, h.buffer_end, h.buffer_current);
    println!("registry        0x{:08X}..0x{:08X} name size {}", h.object_registry_start, h.object_registry_end, h.object_name_size);
    println!("events          {}   threads {}   objects {}   ticks {}", t.events.len(), t.threads.len(), t.objects.len(), t.max_ticks);
    let p = &t.performance;
    println!("context switches {}  preemptions {}  time slices {}  suspensions {}  resumptions {}",
             p.context_switches, p.preemptions, p.time_slices, p.suspensions, p.resumptions);
    println!("interrupts      {} (nested {})  priority inversions {} deterministic, {} undeterministic",
             p.interrupts, p.nested_interrupts, p.deterministic_inversions, p.undeterministic_inversions);
    let pct = |v: i64| if t.max_ticks > 0 { 100.0 * v as f64 / t.max_ticks as f64 } else { 0.0 };
    println!("execution       interrupt {:.2}%  idle {:.2}%  initialize {:.2}%", pct(t.interrupt_ticks), pct(t.idle_ticks), pct(t.initialize_ticks));
    println!("\n{:<28} {:>10} {:>6} {:>8} {:>9} {:>6} {:>6} {:>8}", "thread", "address", "prio", "usage%", "stack", "used%", "events", "status");
    for th in &t.threads {
        let used = if th.stack_size > 0 { 100.0 * (th.stack_size - th.stack_min_available.min(th.stack_size)) as f64 / th.stack_size as f64 } else { 0.0 };
        let prio = if th.highest_priority == u32::MAX { "?".to_string() } else if th.highest_priority == th.lowest_priority { th.highest_priority.to_string() } else { format!("{}-{}", th.highest_priority, th.lowest_priority) };
        println!("{:<28} 0x{:08X} {:>6} {:>7.2}% {:>9} {:>5.1}% {:>6} {:>8}", th.name, th.address, prio, pct(th.usage_ticks), th.stack_size, used, th.total_events, th.status.len());
    }
    println!("\nmost frequent events:");
    let mut pop = t.popularity.clone();
    pop.sort_by(|a, b| b.1.cmp(&a.1));
    for (id, n) in pop.iter().take(8) {
        println!("  {:>6}  {}", n, events::type_name(*id));
    }
}

fn print_events(t: &tml::Trace, n: usize) {
    let names = events::Names::new(t);
    for e in t.events.iter().take(n) {
        let params: Vec<String> = events::parameters(e, &names).into_iter().map(|(c, v)| format!("{c}={v}")).collect();
        println!("{:>6} {:>10} {:<18} {:<34} next={:<18} {}", e.index, e.ticks, names.context(e.context),
                 events::type_name(e.id), names.context(e.next_context), params.join(" "));
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let load = |p: &str| tml::load(&PathBuf::from(p)).unwrap_or_else(|e| {
        eprintln!("{p}: {e}");
        std::process::exit(1)
    });
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => print!("{USAGE}"),
        Some("--summary") if args.len() == 2 => summary(&load(&args[1])),
        Some("--events") if args.len() >= 2 => {
            print_events(&load(&args[1]), args.get(2).and_then(|n| n.parse().ok()).unwrap_or(50))
        }
        Some("--dump") if args.len() == 3 => {
            if let Err(e) = tml::raw_dump(&PathBuf::from(&args[1]), &PathBuf::from(&args[2])) {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        Some(a) if a.starts_with('-') => {
            eprint!("{USAGE}");
            std::process::exit(2);
        }
        file => {
            let file = file.map(PathBuf::from);
            let options = eframe::NativeOptions {
                viewport: eframe::egui::ViewportBuilder::default()
                    .with_title("TraceX for Linux")
                    .with_app_id("tracex-linux")
                    .with_inner_size([1400.0, 820.0])
                    .with_min_inner_size([700.0, 400.0])
                    .with_drag_and_drop(true),
                ..Default::default()
            };
            if let Err(e) = eframe::run_native("TraceX for Linux", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, file))))) {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    }
}
