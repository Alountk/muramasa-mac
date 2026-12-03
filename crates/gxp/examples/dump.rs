//! `cargo run -p gxp --example dump -- <file>`: list the GXP programs found in a file and group them by size.
use std::collections::BTreeMap;

fn main() {
    let path = std::env::args().nth(1).expect("usage: dump <file>");
    let data = std::fs::read(&path).expect("cannot read the file");
    let programs = gxp::find_programs(&data);
    let total: u64 = programs.iter().map(|p| p.header.size as u64).sum();
    println!("{} programs, {} bytes in total", programs.len(), total);
    let decoded = programs
        .iter()
        .filter_map(|p| p.instructions())
        .collect::<Vec<_>>();
    let mut distinct = std::collections::BTreeSet::new();
    decoded.iter().flatten().for_each(|i| {
        distinct.insert(*i);
    });
    println!(
        "{} of {} programs have a consistent code range: {} instructions, {} distinct",
        decoded.len(),
        programs.len(),
        decoded.iter().map(Vec::len).sum::<usize>(),
        distinct.len()
    );
    let mut by_size: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (i, p) in programs.iter().enumerate() {
        by_size.entry(p.header.size).or_default().push(i);
    }
    for (size, members) in &by_size {
        let first = &programs[members[0]];
        let mut line = format!("size {size:4}: {:2} programs", members.len());
        if members.len() > 1 {
            // union of the byte ranges where each member differs from the first one
            let mut diff = std::collections::BTreeSet::new();
            for &m in &members[1..] {
                for r in gxp::differing_ranges(first, &programs[m]).unwrap() {
                    diff.extend(r);
                }
            }
            line += &format!(", {} byte offsets differ among them", diff.len());
        }
        println!("{line}");
    }
}
