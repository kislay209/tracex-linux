# tracex-linux

**A native Linux viewer for Eclipse ThreadX (Azure RTOS) TraceX trace files (`.trx`), with no Windows and no Wine.**

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Platform: Linux](https://img.shields.io/badge/platform-Linux-informational)
![Rust](https://img.shields.io/badge/made%20with-Rust-orange)
![ThreadX](https://img.shields.io/badge/RTOS-Eclipse%20ThreadX-6f42c1)

![Time view of a ThreadX trace: threads, context switches, events and the event details panel](assets/screenshots/time.png)

[TraceX](https://github.com/eclipse-threadx/tracex) is the official tool for looking at what a ThreadX
application did: which thread ran when, every RTOS call, context switches, priority inversions, stack use.
It only runs on Windows. **tracex-linux** opens the same trace files natively on Linux, so you can debug ThreadX
firmware (STM32 / STM32CubeIDE, NXP, Renesas, Microchip, any Cortex-M or Cortex-A target) without leaving your
Linux machine.

It reads the traces with **TraceX's own C trace-file library**, so the events, context switches, priority
inversions and statistics are exactly the ones TraceX shows. The GUI is written in Rust with
[egui](https://github.com/emilk/egui).

- Time view and sequential view with zoom, pan and keyboard navigation
- 545 event types decoded (ThreadX, NetX / NetX Duo, FileX, USBX, user events) with TraceX's icons
- Thread state lines (ready, sleeping, waiting on queue / semaphore / mutex / event flags ...)
- Priority inversion detection (deterministic and undeterministic)
- Execution profile, performance statistics, stack usage, popular services, NetX and FileX statistics
- Opens `.trx`, Intel HEX and S-record memory dumps; CSV export; command-line summary mode

## Quick start

```sh
git clone https://github.com/kislay209/tracex-linux.git
cd tracex-linux
./install.sh                       # needs Rust and a C++ compiler
tracex-linux my_trace.trx
```

No trace yet? TraceX ships demo traces in
[`src/MsixPackageProject/TraceFiles`](https://github.com/eclipse-threadx/tracex/tree/main/src/MsixPackageProject/TraceFiles)
(`demo_threadx.trx`, `demo_netx_tcp.trx`, ...). How to record one on your own board is
[described below](#getting-a-trace-from-the-stm32n6-board).

## Screenshots

| Sequential view (events one after another) | Execution profile |
| --- | --- |
| ![Sequential view](assets/screenshots/seq.png) | ![Execution profile window](assets/screenshots/profile.png) |

| NetX Duo trace with priority inversions (red) and NetX statistics |
| --- |
| ![NetX statistics and priority inversions](assets/screenshots/netx.png) |

## What it shows

| View / window | Content |
| --- | --- |
| **Time view** | one row per context (Interrupt, Initialize/Idle, each thread); events as two-letter icons at their time stamp; green bar = context that is running; black line = context switch |
| **Sequential view** | the same, one event after another (no time gaps) |
| Thread status line | coloured line at the bottom of each thread row: ready, suspended, sleeping, waiting on queue / semaphore / mutex / event flags / pools / NetX |
| Priority inversions | pink (deterministic) and red (undeterministic) shading, as detected by TraceX |
| Details panel | every field of the selected event with decoded values (object names, thread states, wait options, IP addresses, socket states ...), delta to a second marker, and the thread's statistics |
| Analysis menu | Execution profile, Performance statistics, Thread stack usage, Popular services, NetX statistics, FileX statistics, Trace file information |
| Search menu | Find by value (any parameter, context, event type, priority, raw time stamp), Go to event / time, next/previous priority inversion |
| File menu | open `.trx`, Intel HEX or S-record dumps; reload (F5); export events as CSV; TraceX raw text dump |

545 event types (ThreadX, NetX/NetX Duo, FileX, USBX, user events) are known, with TraceX's icons.

## Build and install (details)

Needs Rust (`pacman -S rust`) and a C++ compiler.

```sh
git clone https://github.com/kislay209/tracex-linux.git
cd tracex-linux
./install.sh            # builds release, installs ~/.local/bin/tracex-linux and a desktop entry
tracex-linux            # or: tracex-linux file.trx
```

`./install.sh --uninstall` removes it again. Without installing: `cargo run --release -- file.trx`.

Command line (no window):

```sh
tracex-linux --summary file.trx       # statistics, threads, most frequent events
tracex-linux --events file.trx 100    # first 100 events, decoded
tracex-linux --dump file.trx out.txt  # TraceX raw text dump
```

Settings (recent files, view mode, tick rate, theme) are kept in `~/.config/tracex-linux/config.json`.

## Mouse and keys

| Input | Action |
| --- | --- |
| click / Shift+click | select an event / set the delta marker |
| right-click | event menu (next/previous of the same type or context, copy details) |
| wheel, `+` / `-` | zoom at the cursor / centre; `0` = whole trace, `1` = full-size icons |
| Shift+wheel, drag | pan |
| wheel over the names, Ctrl+wheel | scroll the rows |
| `←` `→`, Home, End | previous / next / first / last event |
| Ctrl / Alt / Shift + `←` `→` | same context / same event type / context switch |
| `T` | toggle Time / Sequential view |
| Ctrl+F, F3, Shift+F3, Ctrl+G | find, next / previous match, go to |

## Time units

ThreadX time stamps are raw counter ticks. On Cortex-M (STM32N6) the ThreadX port uses the DWT
cycle counter, so set **View > Time-stamp rate** to the CPU clock in MHz (for example 400 or 800)
to see times in µs / ms.

## Getting a trace from the STM32N6 board

1. In `tx_user.h` (or CubeMX ThreadX settings) enable `TX_ENABLE_EVENT_TRACE`.
2. In `App_ThreadX_Init()` (USER CODE block):

   ```c
   static UCHAR TraceBuf[64 * 1024];
   tx_trace_enable(TraceBuf, sizeof(TraceBuf), 40);   /* 40 = registry entries for object names */
   ```

3. Run, stop at the point of interest (breakpoint or pause), then save the buffer, e.g. in the
   VS Code debug console:

   ```
   -exec dump binary memory /tmp/trace.trx &TraceBuf ((char*)&TraceBuf)+sizeof(TraceBuf)
   ```

   or with STM32CubeProgrammer *Read memory > Save as* (`.bin`, `.hex` or `.srec` all work).
   With the D-cache on, clean it (`SCB_CleanDCache()`) before saving, or put `TraceBuf` in
   non-cacheable RAM, otherwise the newest events may still be in the cache.
4. `tracex-linux /tmp/trace.trx`

## How it is built

| Path | Content |
| --- | --- |
| `tml/` | TraceX Trace Management Library (`tml_library.cpp/.h`) from TraceX 6.4.1, made to build on Linux by `tools/vendor_tml.py` (Windows' 32-bit `unsigned long` mapped to `uint32_t`, printf formats, temporary file for HEX/S-record conversion). The algorithms are unchanged. |
| `src/event_table.rs` | generated by `tools/gen_event_table.py` from TraceX's C# event tables (names, icons, colours, parameter names) |
| `src/tml.rs` | loads a trace through the library into Rust data |
| `src/events.rs` | decoding of event parameters (as TraceX `Event.cs`) |
| `src/model.rs` | rows, sorting, navigation |
| `src/view.rs` | the Time / Sequential canvas |
| `src/app.rs` | menus, panels, analysis windows, settings |

To update from a newer TraceX source:

```sh
git clone https://github.com/eclipse-threadx/tracex.git
python3 tools/vendor_tml.py tracex/src/ELTMLManaged
python3 tools/gen_event_table.py tracex/src
cargo build --release
```

Differences from TraceX: no custom user-event definition file, no "Popular services" bar chart
(a table instead). The NetX IP status and FileX attribute fields are decoded bit by bit (TraceX
always prints the first name for these).

## Licence

MIT. Contains code and tables from Eclipse ThreadX TraceX (Copyright (c) Microsoft Corporation,
MIT licence), see `LICENSE`.
