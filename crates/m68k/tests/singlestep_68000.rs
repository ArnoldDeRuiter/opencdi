//! Opt-in SingleStepTests 68000 state-conformance run; clock counts are reported only (68070 tables differ).

use m68k::{AddressBus, CpuCore, CpuType, StepResult};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;

const MASK: u32 = 0x00FF_FFFF;

struct FlatBus {
    mem: Vec<u8>,
    touched: Vec<u32>,
    odd_word: bool,
}

impl FlatBus {
    fn new() -> Self {
        Self { mem: vec![0; 1 << 24], touched: Vec::new(), odd_word: false }
    }
    fn poke(&mut self, addr: u32, v: u8) {
        let a = addr & MASK;
        self.touched.push(a);
        self.mem[a as usize] = v;
    }
    fn peek(&self, addr: u32) -> u8 {
        self.mem[(addr & MASK) as usize]
    }
    fn clear(&mut self) {
        for a in self.touched.drain(..) {
            self.mem[a as usize] = 0;
        }
        self.odd_word = false;
    }
}

impl AddressBus for FlatBus {
    fn read_byte(&mut self, a: u32) -> u8 {
        self.peek(a)
    }
    fn read_word(&mut self, a: u32) -> u16 {
        if a & 1 != 0 {
            self.odd_word = true;
        }
        u16::from_be_bytes([self.peek(a), self.peek(a.wrapping_add(1))])
    }
    fn read_long(&mut self, a: u32) -> u32 {
        if a & 1 != 0 {
            self.odd_word = true;
        }
        u32::from_be_bytes([self.peek(a), self.peek(a.wrapping_add(1)), self.peek(a.wrapping_add(2)), self.peek(a.wrapping_add(3))])
    }
    fn write_byte(&mut self, a: u32, v: u8) {
        self.poke(a, v);
    }
    fn write_word(&mut self, a: u32, v: u16) {
        if a & 1 != 0 {
            self.odd_word = true;
        }
        let b = v.to_be_bytes();
        self.poke(a, b[0]);
        self.poke(a.wrapping_add(1), b[1]);
    }
    fn write_long(&mut self, a: u32, v: u32) {
        if a & 1 != 0 {
            self.odd_word = true;
        }
        for (i, b) in v.to_be_bytes().iter().enumerate() {
            self.poke(a.wrapping_add(i as u32), *b);
        }
    }
}

fn num(v: &Value, key: &str) -> u32 {
    v[key].as_u64().unwrap_or_else(|| panic!("missing {key}")) as u32
}

fn load(cpu: &mut CpuCore, bus: &mut FlatBus, st: &Value) {
    for i in 0..8 {
        cpu.dar[i] = num(st, &format!("d{i}"));
    }
    for i in 0..7 {
        cpu.dar[8 + i] = num(st, &format!("a{i}"));
    }
    let sr = num(st, "sr") as u16;
    let (usp, ssp) = (num(st, "usp"), num(st, "ssp"));
    cpu.set_sr_noint_nosp(sr | 0x2000);
    cpu.dar[15] = ssp;
    cpu.sp[0] = usp;
    if sr & 0x2000 == 0 {
        cpu.set_sr(sr);
        cpu.dar[15] = usp;
    }
    let pc = num(st, "pc");
    cpu.pc = pc;
    for (i, w) in st["prefetch"].as_array().unwrap().iter().enumerate() {
        let b = (w.as_u64().unwrap() as u16).to_be_bytes();
        bus.poke(pc.wrapping_add(2 * i as u32), b[0]);
        bus.poke(pc.wrapping_add(2 * i as u32 + 1), b[1]);
    }
    for e in st["ram"].as_array().unwrap() {
        bus.poke(e[0].as_u64().unwrap() as u32, e[1].as_u64().unwrap() as u8);
    }
}

fn check(cpu: &CpuCore, bus: &FlatBus, st: &Value) -> Vec<String> {
    let mut errs = Vec::new();
    let mut cmp = |name: String, got: u32, want: u32| {
        if got != want {
            errs.push(format!("{name}={got:#x} want {want:#x}"));
        }
    };
    for i in 0..8 {
        cmp(format!("d{i}"), cpu.dar[i], num(st, &format!("d{i}")));
    }
    for i in 0..7 {
        cmp(format!("a{i}"), cpu.dar[8 + i], num(st, &format!("a{i}")));
    }
    let sup = cpu.get_sr() & 0x2000 != 0;
    let (usp, ssp) = if sup { (cpu.sp[0], cpu.dar[15]) } else { (cpu.dar[15], cpu.sp[4]) };
    cmp("usp".into(), usp, num(st, "usp"));
    cmp("ssp".into(), ssp, num(st, "ssp"));
    cmp("sr".into(), cpu.get_sr() as u32, num(st, "sr"));
    cmp("pc".into(), cpu.pc, num(st, "pc"));
    for e in st["ram"].as_array().unwrap() {
        let (a, v) = (e[0].as_u64().unwrap() as u32, e[1].as_u64().unwrap() as u8);
        cmp(format!("ram[{a:#x}]"), bus.peek(a) as u32, v as u32);
    }
    errs
}

#[derive(Default)]
struct Tally {
    pass: u64,
    fail: u64,
    exception: u64,
    odd: u64,
    clk_match: u64,
    clk_total: u64,
    first_fail: Option<String>,
}

fn vector_dir() -> Option<PathBuf> {
    if let Ok(d) = std::env::var("M68K_SST_DIR") {
        return Some(d.into());
    }
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../local/singlestep-68000");
    d.is_dir().then_some(d)
}

fn group(file: &str) -> String {
    file.trim_end_matches(".json").split('.').next().unwrap().to_string()
}

#[test]
fn singlestep_68000_state_conformance() {
    let Some(dir) = vector_dir().filter(|d| d.is_dir()) else {
        eprintln!("SingleStepTests vectors absent; run crates/m68k/tests/fetch-singlestep.sh");
        return;
    };
    let filter = std::env::var("M68K_SST_FILTER").ok();
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    let mut bus = FlatBus::new();
    let mut groups: BTreeMap<String, Tally> = BTreeMap::new();
    for path in &files {
        let fname = path.file_name().unwrap().to_string_lossy().into_owned();
        if filter.as_ref().is_some_and(|f| !fname.starts_with(f.as_str())) {
            continue;
        }
        let tests: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let tally = groups.entry(group(&fname)).or_default();
        for t in tests.as_array().unwrap() {
            let mut cpu = CpuCore::new();
            cpu.set_cpu_type(CpuType::SCC68070);
            cpu.reset(&mut bus);
            bus.clear();
            cpu.last_exception_vector = None;
            load(&mut cpu, &mut bus, &t["initial"]);
            let res = cpu.step(&mut bus);
            let excepted = cpu.last_exception_vector.is_some() || !matches!(res, StepResult::Ok { .. });
            if excepted {
                tally.exception += 1;
            } else if bus.odd_word || cpu.pc & 1 != 0 {
                tally.odd += 1;
            } else {
                if let StepResult::Ok { cycles } = res {
                    tally.clk_total += 1;
                    if cycles as u64 == t["length"].as_u64().unwrap() {
                        tally.clk_match += 1;
                    }
                }
                let errs = check(&cpu, &bus, &t["final"]);
                if errs.is_empty() {
                    tally.pass += 1;
                } else {
                    tally.fail += 1;
                    if std::env::var("M68K_SST_VERBOSE").is_ok() && tally.fail <= 6 {
                        eprintln!("  {}: {} (initial sr {:#x})", t["name"].as_str().unwrap(), errs.join(", "), num(&t["initial"], "sr"));
                    }
                    tally.first_fail.get_or_insert_with(|| format!("{}: {}", t["name"].as_str().unwrap(), errs.join(", ")));
                }
            }
            bus.clear();
        }
    }
    let (mut p, mut f, mut x, mut o) = (0, 0, 0, 0);
    for (g, t) in &groups {
        eprintln!(
            "{g:8} pass {:5} fail {:5} exception {:5} odd {:5} clocks-equal {}/{}{}",
            t.pass, t.fail, t.exception, t.odd, t.clk_match, t.clk_total,
            t.first_fail.as_ref().map(|s| format!("  first: {s}")).unwrap_or_default()
        );
        p += t.pass;
        f += t.fail;
        x += t.exception;
        o += t.odd;
    }
    eprintln!("total pass {p} fail {f} exception {x} odd {o}");
    let mut bad = Vec::new();
    for (g, t) in &groups {
        let want = KNOWN_FAILS.iter().find(|(n, _)| n == g).map_or(0, |(_, c)| *c);
        if filter.is_none() && t.fail != want {
            bad.push(format!("{g}: {} failures, recorded {want}", t.fail));
        }
    }
    assert!(bad.is_empty(), "state failure counts changed: {bad:?}");
}

// Recorded divergences from the 68000 vectors; a count change means behaviour changed.
const KNOWN_FAILS: &[(&str, u64)] = &[
    ("ASL", 2),   // two outlier vectors whose final state is unrelated to the initial one
    ("ASR", 3736), // register-count shift past the operand width: C and X differ
    ("CHK", 321),  // N flag after an in-range check
    ("DIVS", 1900), // flags on overflow
    ("DIVU", 1248), // C not cleared on overflow
    ("LINK", 1005), // LINK A7 pushes the pre-decrement A7
    ("RTE", 4011), // 68010-style frame with a format word, as on the 68070
];
