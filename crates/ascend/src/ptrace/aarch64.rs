//! What a process stopped on 64-bit ARM looks like.

use libc::c_long;

pub use libc::user_regs_struct as Regs;

/// The system calls that wait for one of several files.
pub const POLLS: &[c_long] = &[libc::SYS_ppoll];
/// The system calls a game may wait for a key in.
pub const WAITS: &[c_long] = &[libc::SYS_ppoll, libc::SYS_read, libc::SYS_pselect6];

/// The instruction of a system call.
pub const CALL: [u8; 4] = 0xd400_0001_u32.to_le_bytes();
/// The set of floating point and vector registers.
pub const VECTORS: usize = 2;

/// The system calls of a table at x19, x20 of them, each entry its number, four arguments and answer; then a trap.
pub const STUB: [u8; 36] = code([
    0xa940_0268, // ldp x8, x0, [x19]
    0xa941_0a61, // ldp x1, x2, [x19, #16]
    0xf940_1263, // ldr x3, [x19, #32]
    0xd400_0001, // svc #0
    0xf900_1660, // str x0, [x19, #40]
    0x9100_c273, // add x19, x19, #48
    0xf100_0694, // subs x20, x20, #1
    0x54ff_ff21, // b.ne back to the first
    0xd420_0000, // brk #0
]);

const fn code(words: [u32; 9]) -> [u8; 36] {
    let mut out = [0; 36];
    let mut i = 0;
    while i < out.len() {
        out[i] = words[i / 4].to_le_bytes()[i % 4];
        i += 1;
    }
    out
}

/// `at` about to run the stub at `stub`, for the table at `table`, of `calls` calls.
pub fn runs(at: &Regs, stub: u64, table: u64, calls: u64) -> Regs {
    let mut r = *at;
    (r.pc, r.regs[19], r.regs[20]) = (stub, table, calls);
    r
}

/// Where it runs on.
pub fn place(r: &Regs) -> u64 {
    r.pc
}

pub fn stack(r: &Regs) -> u64 {
    r.sp
}

/// What its last system call answered.
pub fn answer(r: &Regs) -> u64 {
    r.regs[0]
}

/// The system call it is about to make, and its first three arguments.
pub fn asks(r: &Regs) -> (u64, [u64; 3]) {
    (r.regs[8], [r.regs[0], r.regs[1], r.regs[2]])
}

/// `at` about to make a system call.
pub fn calls(at: &Regs, nr: c_long, a: [u64; 6]) -> Regs {
    let mut r = *at;
    r.regs[..6].copy_from_slice(&a);
    r.regs[8] = nr as u64;
    r
}

/// `at` as if the system call it is about to make had answered `n`.
pub fn answered(at: &Regs, n: u64) -> Regs {
    let mut r = *at;
    r.pc += CALL.len() as u64;
    r.regs[0] = n;
    r
}

/// The registers of a process that was stopped in a system call that starts over, about to make it. Here the kernel has seen to that
/// before it tells of the stop.
pub fn starts_over(r: Regs) -> Option<Regs> {
    Some(r)
}
