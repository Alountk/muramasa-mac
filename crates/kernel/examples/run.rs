//! Runs the user's own game from the modules' start routines to the executable's, stopping at the first thing we
//! do not implement yet: an instruction the interpreter does not model, or an import the kernel lacks. Imports
//! are logged. Usage:
//! `cargo run --release -p kernel --example run -- game/eboot.bin.elf [modules-dir] [max-steps] [max-import-calls]`
//! `MURAMASA_PNG_DRAWS=from-to` limits `MURAMASA_PNG` to that range of the scene's draws.
//! `MURAMASA_TEXTURE=w0,w1,w2,w3` with `MURAMASA_TEXTURE_PNG=file.png` writes one texture at the end.
//! `MURAMASA_RENDER_BENCH=n` times the rendering of the last scene (with `MURAMASA_PNG` set).
//! `MURAMASA_GPU=scale` (with `MURAMASA_PNG`) draws the last scene on the GPU at that multiple of 960 x 544, times it
//! and compares the scale-1 picture with the CPU one.
//! `MURAMASA_BARE=1` runs with no per-step logging at all, to time the interpreter itself.
use cpu::Cpu;
use kernel::{Event, System, SystemError};
use sce::Module;
use std::collections::HashMap;
use std::path::PathBuf;

/// The modules the executable's own loader brings in, in the order we start them.
const MODULES: [&str; 5] = ["libc", "libfios2", "libult", "libface", "libsmart"];

fn main() {
    let mut args = std::env::args().skip(1);
    let eboot = PathBuf::from(
        args.next()
            .expect("usage: run <eboot.bin.elf> [modules-dir] [max-steps] [max-calls]"),
    );
    let modules_dir = args
        .next()
        .map_or_else(|| eboot.with_file_name("modules"), PathBuf::from);
    let max_steps: u64 = args
        .next()
        .map_or(50_000_000, |s| s.parse().expect("steps"));
    let max_calls: u32 = args.next().map_or(100, |s| s.parse().expect("calls"));
    let names = import_names();

    let mut system = System::new();
    system
        .kernel
        .set_keep_scenes_by_sync(std::env::var_os("MURAMASA_PNG_EVERY").is_some());
    system.lenient = std::env::var_os("MURAMASA_LENIENT").is_some();
    // MURAMASA_TRACE_IO=1 prints every sceIoOpen and sceIoGetstat (path and result) to stderr.
    system.kernel.trace_io = std::env::var_os("MURAMASA_TRACE_IO").is_some();
    // MURAMASA_TRACE_LIBC=1 prints memcpy, strlen and strcasecmp calls with the start of their pointer arguments.
    system.kernel.trace_libc = std::env::var_os("MURAMASA_TRACE_LIBC").is_some();
    // MURAMASA_PAD="start@30-31,cross@40-41" holds buttons between two moments of virtual time (seconds, decimals
    // allowed), to get past screens that wait for the player. Names: start select up down left right cross circle
    // square triangle l1 r1.
    if let Some(spec) = std::env::var_os("MURAMASA_PAD") {
        system.kernel.pad_script = kernel::parse_pad_script(&spec.to_string_lossy())
            .unwrap_or_else(|e| panic!("MURAMASA_PAD: {e}"));
    }
    // `app0:` is the game's own content: MURAMASA_APP0 lists host directories, a patch before its base.
    if let Some(dirs) = std::env::var_os("MURAMASA_APP0") {
        system
            .kernel
            .mount("app0", std::env::split_paths(&dirs).collect());
    }
    let mut cpu = Cpu::new(0);
    let (stack_base, stack_size) = (0x7000_0000u32, 0x10_0000u32);
    system.memory.map(stack_base, stack_size).expect("stack");
    cpu.r[13] = stack_base + stack_size;

    let mut starts = Vec::new();
    for name in MODULES {
        let path = modules_dir.join(format!("{name}.suprx.elf"));
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let module = Module::parse(&bytes).expect("parse module");
        let loaded = system.load(&module, true).expect("load module");
        starts.push((name.to_string(), loaded.start | 1));
    }
    let bytes = std::fs::read(&eboot).expect("read eboot");
    let module = Module::parse(&bytes).expect("parse eboot");
    let loaded = system.load(&module, false).expect("load eboot");
    // MURAMASA_WATCH=0xaddr prints every instruction that changes the 8 bytes at that guest address.
    system.set_watch(
        std::env::var("MURAMASA_WATCH")
            .ok()
            .and_then(|v| u32::from_str_radix(v.trim_start_matches("0x"), 16).ok()),
    );

    starts.push(("eboot".to_string(), loaded.start | 1));

    let mut total = 0u64;
    // The last events, kept cheap: an executed instruction is only its address (formatting a line per instruction
    // dominated the run time).
    let mut tail: std::collections::VecDeque<(u32, Option<String>)> = Default::default();
    let mut calls = 0u32;
    let png_every: Option<usize> = std::env::var("MURAMASA_PNG_EVERY")
        .ok()
        .and_then(|v| v.parse().ok());
    // Frames presented over the whole run: `SCE_GXM_TERMINATE` restarts the kernel's own counter, so we count the growth.
    let (mut ended_total, mut ended_seen, mut last_dumped) = (0usize, 0usize, 0usize);
    for (name, start) in starts {
        println!("-- {name}: start at {start:#x}");
        let mut stop = None;
        if std::env::var_os("MURAMASA_BARE").is_some() {
            let r =
                system.run_thread_observed(&mut cpu, start, &[0, 0], max_steps, |_, _| {}, |_| {});
            println!("{name}: {r:?}");
            // As in the normal path, a failed start ends the run: later starts would run on a broken state.
            if r.is_err() {
                return;
            }
            continue;
        }
        let result = system.run_thread_observed(
            &mut cpu,
            start,
            &[0, 0],
            max_steps,
            |cpu, event| {
                total += 1;
                tail.push_back((
                    cpu.r[15],
                    (!matches!(event, Event::Executed)).then(|| format!("{event:?}")),
                ));
                if tail.len() > 12 {
                    tail.pop_front();
                }
                if let Event::Called { library, nid, args }
                | Event::Unhandled { library, nid, args } = event
                {
                    let marker = if matches!(event, Event::Unhandled { .. }) {
                        "UNHANDLED "
                    } else {
                        ""
                    };
                    let label = names.get(nid).map_or("?", String::as_str);
                    println!(
                    "{total:>9}: {marker}{library}::{label} ({nid:#x}) r0={:#x} r1={:#x} r2={:#x}",
                    args[0], args[1], args[2]
                );
                    calls += 1;
                    if calls >= max_calls && stop.is_none() {
                        stop = Some(());
                    }
                }
            },
            |system| {
                // MURAMASA_PNG_EVERY=N writes MURAMASA_PNG's picture again each time N more frames have been presented,
                // as `<stem>_<frame count>.png`, to find the title screen and the menu in one run.
                let now = system.kernel.gxm().presented as usize;
                if now != ended_seen {
                    // A shorter list means the library was terminated and started again from zero.
                    ended_total +=
                        now.saturating_sub(if now < ended_seen { 0 } else { ended_seen });
                    ended_seen = now;
                }
                if let Some(every) = png_every.filter(|&n| n > 0) {
                    if ended_total != last_dumped && ended_total % every == 0 {
                        last_dumped = ended_total;
                        write_picture(system, Some(ended_total));
                    }
                }
            },
        );
        match result {
            Ok(status) => {
                println!("-- {name}: start ended with status {status:#x}");
                gxm_report(&system);
            }
            Err(e) => {
                report(&e, &cpu, &system);
                println!("last events:");
                for (pc, event) in &tail {
                    match event {
                        Some(event) => println!("  pc {pc:#010x} {event}"),
                        None => println!("  pc {pc:#010x} Executed"),
                    }
                }
                return;
            }
        }
        if stop.is_some() {
            println!("import call limit");
            gxm_report(&system);
            return;
        }
    }
}

/// `MURAMASA_GPU`: draws the scene on the GPU, prints the time of a picture at `scale` and how far the scale-1 picture
/// is from the CPU one, and writes the scaled picture next to `path` as `<stem>_gpu<scale>.png`.
fn gpu_report(
    scene: &[kernel::DrawCall],
    system: &System,
    cpu: &render::Picture,
    scale: u32,
    path: &std::path::Path,
) {
    let gpu = match gpu::Gpu::headless() {
        Ok(g) => g,
        Err(e) => return println!("gpu: {e}"),
    };
    let preparing = std::time::Instant::now();
    let prepared = render::prepare_scene(scene, &system.memory);
    let prepare_ms = preparing.elapsed().as_secs_f64() * 1000.0;
    let one = match gpu.render_image(&prepared, 1) {
        Ok(i) => i,
        Err(e) => return println!("gpu: {e}"),
    };
    let (mut worst, mut off, mut total) = (0u8, 0usize, 0u64);
    for (a, b) in cpu.rgba.iter().zip(&one.rgba) {
        let d = a.abs_diff(*b);
        worst = worst.max(d);
        off += usize::from(d > 8);
        total += u64::from(d);
    }
    println!(
        "gpu: scale 1 against the CPU picture: mean difference {:.3}, largest {worst}, {off} of {} channels off by more than 8",
        total as f64 / cpu.rgba.len() as f64,
        cpu.rgba.len()
    );
    let runs = 20;
    let started = std::time::Instant::now();
    let mut image = None;
    for _ in 0..runs {
        match gpu.render_image(&prepared, scale) {
            Ok(i) => image = Some(i),
            Err(e) => return println!("gpu: {e}"),
        }
    }
    println!(
        "gpu: {} draws at {}x{}: {:.1} ms a picture (drawing and reading it back; preparing the scene took {:.1} ms and is not counted, while the CPU figure above includes it)",
        scene.len(),
        960 * scale,
        544 * scale,
        started.elapsed().as_secs_f64() * 1000.0 / f64::from(runs),
        prepare_ms
    );
    if let Some(image) = image {
        let mut file = path.to_path_buf();
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        file.set_file_name(format!("{stem}_gpu{scale}.png"));
        let png = render::encode_png(image.width as u32, image.height as u32, &image.rgba);
        match std::fs::write(&file, png) {
            Ok(()) => println!("wrote {}", file.display()),
            Err(e) => println!("cannot write {}: {e}", file.display()),
        }
    }
}

/// Writes MURAMASA_PNG's picture of the last scene that ended (software renderer, see crates/render); with a
/// frame count the file name gets `_<count>` before the extension.
fn write_picture(system: &System, frames: Option<usize>) {
    let Some(mut path) = std::env::var_os("MURAMASA_PNG").map(PathBuf::from) else {
        return;
    };
    // Known limit: textures are read from guest memory now, not as the GPU read them when the scene ran, so a
    // texture the game rewrote in between shows its new pixels (the picture is taken right after the present).
    // A periodic picture shows the scene whose fragment sync object the display queue just named; the final one, the last scene.
    let draws = system.kernel.draws();
    let scene = match frames {
        Some(_) => draws.scene_for_sync(system.kernel.gxm().last_presented),
        None => Some(draws.last_scene.as_slice()),
    };
    let Some(scene) = scene.filter(|s| !s.is_empty()) else {
        return;
    };
    if let Some(n) = frames {
        let stem = path
            .file_stem()
            .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
        path.set_file_name(format!("{stem}_{n}.png"));
    }
    // MURAMASA_PNG_DRAWS=from-to renders only that range of the scene's draws (first draw 0, `to` included).
    let range = std::env::var("MURAMASA_PNG_DRAWS").ok().and_then(|v| {
        let (a, b) = v.split_once('-')?;
        let (a, b) = (a.parse::<usize>().ok()?, b.parse::<usize>().ok()?);
        (a <= b).then_some((a, b))
    });
    let scene = match range {
        Some((a, b)) => &scene[a.min(scene.len())..b.saturating_add(1).min(scene.len())],
        None => scene,
    };
    // MURAMASA_RENDER_BENCH=n renders the scene n more times and prints the time of one picture.
    // Only for the final scene: a periodic picture is of an intermediate one and would repeat the benchmark.
    if let Some(n) = std::env::var("MURAMASA_RENDER_BENCH")
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|n| *n > 0 && frames.is_none())
    {
        let started = std::time::Instant::now();
        for _ in 0..n {
            std::hint::black_box(render::render_scene(scene, &system.memory));
        }
        println!(
            "render: {} draws, {:.1} ms a picture",
            scene.len(),
            started.elapsed().as_secs_f64() * 1000.0 / f64::from(n)
        );
    }
    let picture = render::render_scene(scene, &system.memory);
    if let Some(scale) = std::env::var("MURAMASA_GPU")
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|s| *s > 0 && frames.is_none())
    {
        gpu_report(scene, system, &picture, scale, &path);
    }
    match std::fs::write(&path, picture.to_png()) {
        Ok(()) => println!("wrote {}", path.display()),
        Err(e) => println!("cannot write {}: {e}", path.display()),
    }
}

/// MURAMASA_TEXTURE="w0,w1,w2,w3" (the four control words, hex) with MURAMASA_TEXTURE_PNG=file.png writes that
/// texture as the guest's memory holds it now.
fn write_texture(system: &System) {
    let (Some(words), Some(path)) = (
        std::env::var("MURAMASA_TEXTURE").ok(),
        std::env::var_os("MURAMASA_TEXTURE_PNG"),
    ) else {
        return;
    };
    let words: Vec<u32> = words
        .split(',')
        .filter_map(|w| u32::from_str_radix(w.trim().trim_start_matches("0x"), 16).ok())
        .collect();
    let Ok(words) = <[u32; 4]>::try_from(words) else {
        println!("MURAMASA_TEXTURE needs four hex words");
        return;
    };
    match render::decode_texture(words, &system.memory) {
        Some(t) => {
            let png = render::encode_png(t.width as u32, t.height as u32, &t.rgba);
            match std::fs::write(&path, png) {
                Ok(()) => println!("wrote {}", PathBuf::from(path).display()),
                Err(e) => println!("cannot write the texture: {e}"),
            }
        }
        None => println!("the texture is not supported or not readable"),
    }
}

fn gxm_report(system: &System) {
    // The virtual clock runs ahead of the executed instructions whenever every thread waits (the scheduler jumps
    // to the earliest deadline), so this is the time the game lived through, not steps / 200 per microsecond.
    println!("virtual time: {:.1} s", system.kernel.now_us() as f64 / 1e6);
    write_picture(system, None);
    write_texture(system);
    {
        let gxm = system.kernel.gxm();
        println!(
            "gxm: {} scenes, {} presented, {} draws ({} in the last scene)",
            gxm.finished_scenes.len(),
            gxm.presented,
            system.kernel.draws().total,
            system.kernel.draws().last_scene.len()
        );
    }
    // MURAMASA_DRAWS=1 lists the draws of the last scene that ended.
    if std::env::var_os("MURAMASA_DRAWS").is_some() {
        for (i, d) in system.kernel.draws().last_scene.iter().enumerate() {
            let st = &d.state;
            println!(
                "draw {i}: prim {:#x} idx {} x{} vp {:?} vprog {:#x} fprog {:#x} stream0 {:#x} tex0 {:x?}",
                d.primitive,
                d.index_format,
                d.index_count,
                st.viewport,
                d.vertex_program_header,
                d.fragment_program_header,
                st.streams[0],
                st.fragment_textures[0]
            );
            println!(
                "  layout {:?} indices {:?} stream bytes {:?}",
                d.vertex_layout,
                &d.indices[..d.indices.len().min(8)],
                d.stream_data.iter().map(Vec::len).collect::<Vec<_>>()
            );
            if std::env::var_os("MURAMASA_DRAWS_FLOATS").is_some() {
                let floats = |b: &[u8]| {
                    b.chunks_exact(4)
                        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                        .collect::<Vec<_>>()
                };
                println!("  vertex uniform floats {:?}", floats(&d.vertex_uniforms));
                for (i, data) in d.stream_data.iter().enumerate() {
                    println!("  stream {i} floats {:?}", floats(data));
                }
            }
            let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
            println!(
                "  vertex uniforms ({}): {}\n  fragment uniforms ({}): {}",
                d.vertex_uniforms.len(),
                hex(&d.vertex_uniforms),
                d.fragment_uniforms.len(),
                hex(&d.fragment_uniforms)
            );
        }
    }
}

fn names_for(_nid: u32) -> &'static str {
    ""
}

fn report(e: &SystemError, cpu: &Cpu, system: &System) {
    let detail = match e {
        SystemError::Cpu(cpu::Error::Unimplemented { opcode, .. }) => {
            let second = system.memory.read_u16(cpu.r[15] + 2).unwrap_or(0);
            format!("not implemented: {opcode:#06x} {second:#06x}")
        }
        other => format!("{other:?}"),
    };
    println!("stopped at pc {:#010x}: {detail}", cpu.r[15]);
    if let Some(i) = system.import_at(cpu.r[15]) {
        let label = names_for(i.nid);
        println!(
            "  (the pc is the stub of {}::{label} {:#x})",
            i.library, i.nid
        );
    }
    for (i, r) in cpu.r.iter().enumerate() {
        print!("r{i}={r:#010x}{}", if i % 4 == 3 { "\n" } else { " " });
    }
    // MURAMASA_DUMP="0xaddr:len,sp:len,r6:len" hexdumps guest memory (a register name stands for its value).
    if let Some(spec) = std::env::var_os("MURAMASA_DUMP") {
        for item in spec.to_string_lossy().split(',') {
            let Some((at, len)) = item.split_once(':') else {
                continue;
            };
            let address = match at.strip_prefix('r').and_then(|n| n.parse::<usize>().ok()) {
                Some(i) if i < 16 => cpu.r[i],
                _ if at == "sp" => cpu.r[13],
                _ => u32::from_str_radix(at.trim_start_matches("0x"), 16).unwrap_or(0),
            };
            let len: usize = len.parse().unwrap_or(0);
            match system.memory.read(address, len) {
                Ok(bytes) => {
                    for (i, chunk) in bytes.chunks(16).enumerate() {
                        let text: String = chunk
                            .iter()
                            .map(|&b| {
                                if (32..127).contains(&b) {
                                    b as char
                                } else {
                                    '.'
                                }
                            })
                            .collect();
                        let hex: Vec<String> = chunk.iter().map(|b| format!("{b:02x}")).collect();
                        println!(
                            "dump {:#010x}: {:<47} {text}",
                            address + 16 * i as u32,
                            hex.join(" ")
                        );
                    }
                }
                Err(e) => println!("dump {address:#010x}: {e:?}"),
            }
        }
    }
    gxm_report(system);
    for v in system.unbound_variables() {
        println!("unbound imported variable {:#010x} ({})", v.nid, v.library);
    }
    println!("threads (virtual time {} us):", system.kernel.now_us());
    for (uid, name, priority, state) in system.kernel.thread_summary() {
        println!("  {uid:#x} {name:?} priority {priority:#x}: {state}");
    }
}

/// NID -> name from docs/imports.md, when it can be found next to the crate.
fn import_names() -> HashMap<u32, String> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/imports.md");
    let text = std::fs::read_to_string(path).unwrap_or_default();
    text.lines()
        .filter_map(|line| {
            let cells: Vec<&str> = line.split('|').map(str::trim).collect();
            let nid = cells.get(2)?.trim_matches('`').strip_prefix("0x")?;
            let name = cells.get(3)?.trim_matches('`');
            Some((u32::from_str_radix(nid, 16).ok()?, name.to_string()))
        })
        .collect()
}
