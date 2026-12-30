//! What a process stopped on x86-64 looks like.

use libc::c_long;

pub use libc::user_regs_struct as Regs;

/// The system calls that wait for one of several files.
pub const POLLS: &[c_long] = &[libc::SYS_poll, libc::SYS_ppoll];
/// The system calls a game may wait for a key in.
pub const WAITS: &[c_long] = &[
    libc::SYS_ppoll,
    libc::SYS_poll,
    libc::SYS_read,
    libc::SYS_select,
    libc::SYS_pselect6,
];

/// The instruction of a system call.
pub const CALL: [u8; 2] = [0x0f, 0x05];
/// The set of floating point and vector registers.
pub const VECTORS: usize = 0x202;

/// The system calls of a table at rbx, r12 of them, each entry its number, four arguments and answer; then a trap.
pub const STUB: [u8; 35] = [
    0x48, 0x8b, 0x03, 0x48, 0x8b, 0x7b, 0x08, 0x48, 0x8b, 0x73, 0x10, 0x48, 0x8b, 0x53, 0x18, 0x4c, 0x8b, 0x53, 0x20,
    0x0f, 0x05, 0x48, 0x89, 0x43, 0x28, 0x48, 0x83, 0xc3, 0x30, 0x49, 0xff, 0xcc, 0x75, 0xde, 0xcc,
];

/// `at` about to run the stub at `stub`, for the table at `table`, of `calls` calls.
pub fn runs(at: &Regs, stub: u64, table: u64, calls: u64) -> Regs {
    let mut r = *at;
    (r.rip, r.rbx, r.r12) = (stub, table, calls);
    r
}

/// Where it runs on.
pub fn place(r: &Regs) -> u64 {
    r.rip
}

pub fn stack(r: &Regs) -> u64 {
    r.rsp
}

/// What its last system call answered.
pub fn answer(r: &Regs) -> u64 {
    r.rax
}

/// The system call it is about to make, and its first three arguments.
pub fn asks(r: &Regs) -> (u64, [u64; 3]) {
    (r.rax, [r.rdi, r.rsi, r.rdx])
}

/// `at` about to make a system call.
pub fn calls(at: &Regs, nr: c_long, a: [u64; 6]) -> Regs {
    let mut r = *at;
    (r.rax, r.rdi, r.rsi, r.rdx, r.r10, r.r8, r.r9) = (nr as u64, a[0], a[1], a[2], a[3], a[4], a[5]);
    r.orig_rax = u64::MAX;
    r
}

/// `at` as if the system call it is about to make had answered `n`.
pub fn answered(at: &Regs, n: u64) -> Regs {
    let mut r = *at;
    (r.rip, r.rax) = (r.rip + CALL.len() as u64, n);
    r
}

/// The registers of a process that was stopped in a system call that starts over, about to make it. Those of any other as they are,
/// or nothing where it was stopped in one that was answered.
pub fn starts_over(mut r: Regs) -> Option<Regs> {
    if r.orig_rax == u64::MAX {
        return Some(r);
    }
    let cut = (512..=516).contains(&(r.rax as i64).wrapping_neg());
    (r.rip, r.rax, r.orig_rax) = (r.rip - CALL.len() as u64, r.orig_rax, u64::MAX);
    cut.then_some(r)
}
