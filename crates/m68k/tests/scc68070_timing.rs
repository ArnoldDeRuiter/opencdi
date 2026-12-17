//! SCC68070 timing-table spot checks (Philips April 1993, section 6.2).

use m68k::{AddressBus, CpuCore, CpuType, LinearMemoryBus, StepResult};

fn run(words: &[u16], setup: impl FnOnce(&mut CpuCore, &mut LinearMemoryBus)) -> StepResult {
    let mut bus = LinearMemoryBus::new(0x10000);
    bus.write_long(0, 0x8000);
    bus.write_long(4, 0x1000);
    bus.write_long(0x10, 0x2000);
    for (i, w) in words.iter().enumerate() {
        bus.write_word(0x1000 + 2 * i as u32, *w);
    }
    let mut cpu = CpuCore::new();
    cpu.set_cpu_type(CpuType::SCC68070);
    cpu.reset(&mut bus);
    setup(&mut cpu, &mut bus);
    cpu.step(&mut bus)
}

fn clocks(words: &[u16], setup: impl FnOnce(&mut CpuCore, &mut LinearMemoryBus)) -> i32 {
    match run(words, setup) {
        StepResult::Ok { cycles } => cycles,
        other => panic!("step failed: {other:?}"),
    }
}

#[test]
fn register_and_immediate_minimums_match_tables_15_and_22() {
    assert_eq!(clocks(&[0x4E71], |_, _| {}), 7, "NOP");
    assert_eq!(clocks(&[0x7001], |_, _| {}), 7, "MOVEQ #1,D0");
    assert_eq!(clocks(&[0x0640, 0x0001], |_, _| {}), 14, "ADDI.W #1,D0");
}

#[test]
fn branch_stack_and_arithmetic_timings_match_tables_14_and_19() {
    assert_eq!(clocks(&[0x6002], |_, _| {}), 13, "BRA.B");
    assert_eq!(clocks(&[0x6102], |_, _| {}), 21, "BSR.B");
    let mulu = clocks(&[0xC0C1], |c, _| {
        c.dar[0] = 7;
        c.dar[1] = 9;
    });
    assert_eq!(mulu, 76, "MULU D1,D0");
    let divu = clocks(&[0x80C1], |c, _| {
        c.dar[0] = 63;
        c.dar[1] = 9;
    });
    assert_eq!(divu, 130, "DIVU D1,D0");
}

#[test]
fn displacement_move_timings_match_tables_12_and_13() {
    let setup = |c: &mut CpuCore, _: &mut LinearMemoryBus| {
        c.dar[8] = 0x100;
        c.dar[9] = 0x200;
    };
    assert_eq!(clocks(&[0x3368, 0, 0], setup), 29, "MOVE.W d(A0),d(A1)");
    assert_eq!(clocks(&[0x2368, 0, 0], setup), 37, "MOVE.L d(A0),d(A1)");
}

#[test]
fn illegal_instruction_uses_the_68070_short_exception_timing() {
    let mut bus = LinearMemoryBus::new(0x10000);
    bus.write_long(0, 0x8000);
    bus.write_long(4, 0x1000);
    bus.write_long(0x10, 0x2000);
    bus.write_word(0x1000, 0x4AFC);
    let mut cpu = CpuCore::new();
    cpu.set_cpu_type(CpuType::SCC68070);
    cpu.reset(&mut bus);
    assert!(matches!(cpu.step(&mut bus), StepResult::IllegalInstruction { .. }));
    assert_eq!(cpu.take_illegal_exception(&mut bus), 55, "illegal instruction");
}
