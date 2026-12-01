#![allow(dead_code)]

use crate::arch::x86_64::context::switch_context;
use crate::arch::x86_64::{gdt, syscall as sysarch};
use crate::mm::addrspace::{self, AddressSpace};
use alloc::{boxed::Box, vec, vec::Vec};
use core::sync::atomic::{AtomicBool, Ordering};
use spin::Mutex;
use ::x86_64::instructions::interrupts;
use ::x86_64::registers::model_specific::FsBase;
use ::x86_64::VirtAddr;

const STACK_SIZE: usize = 32 * 1024;

#[repr(C, align(16))]
struct FxArea([u8; 512]);

impl FxArea {
    fn new() -> Box<Self> {
        let mut a = Box::new(FxArea([0; 512]));
        a.0[0] = 0x7f; // FCW = 0x037F
        a.0[1] = 0x03;
        a.0[24] = 0x80; // MXCSR = 0x1F80
        a.0[25] = 0x1f;
        a
    }
}

// fxsave [rax] / fxrstor [rax] viết bằng byte, tránh phụ thuộc cờ feature của assembler
unsafe fn fxsave(p: *mut FxArea) {
    core::arch::asm!(".byte 0x0f,0xae,0x00", in("rax") p, options(nostack));
}
unsafe fn fxrstor(p: *const FxArea) {
    core::arch::asm!(".byte 0x0f,0xae,0x08", in("rax") p, options(nostack));
}

#[derive(PartialEq, Clone, Copy)]
enum State {
    Ready,
    Dead,
}

struct Task {
    id: u64,
    rsp: usize,
    state: State,
    entry: Option<Box<dyn FnOnce() + Send>>,
    stack: Option<Box<[u8]>>, // task 0 (kernel_main) dùng stack của bootloader
    asp: Option<AddressSpace>,
    fpu: Box<FxArea>,
    parent: Option<u64>,
    exit_code: i64,
    fds: crate::fs::FdTable,
    fs_base: u64, // TLS của musl; lưu/khôi phục lúc chuyển task
}

impl Task {
    fn kstack_top(&self) -> Option<u64> {
        self.stack.as_ref().map(|s| ((s.as_ptr() as usize + s.len()) & !15) as u64)
    }
}

struct Scheduler {
    tasks: Vec<Box<Task>>,
    current: usize,
    next_id: u64,
    zombies: Vec<(u64, u64, i64)>, // (pid, parent, exit code)
}

static SCHED: Mutex<Scheduler> = Mutex::new(Scheduler { tasks: Vec::new(), current: 0, next_id: 0, zombies: Vec::new() });

impl Scheduler {
    /// Chuyển task chết (trừ task đang chạy) vào `grave` để drop SAU khi nhả lock.
    fn reap(&mut self, grave: &mut Vec<Box<Task>>) {
        let cur_id = self.tasks[self.current].id;
        let mut i = 0;
        while i < self.tasks.len() {
            if self.tasks[i].state == State::Dead && self.tasks[i].id != cur_id {
                let t = self.tasks.remove(i);
                if let Some(p) = t.parent {
                    self.zombies.push((t.id, p, t.exit_code));
                }
                let tid = t.id;
                self.zombies.retain(|z| z.1 != tid); // cha chết: bỏ zombie của nó
                grave.push(t);
            } else {
                i += 1;
            }
        }
        self.current = self.tasks.iter().position(|t| t.id == cur_id).unwrap();
    }
}

pub fn init() {
    let mut s = SCHED.lock();
    s.tasks.push(Box::new(Task {
        id: 0,
        rsp: 0,
        state: State::Ready,
        entry: None,
        stack: None,
        asp: None,
        fpu: FxArea::new(),
        parent: None,
        exit_code: 0,
        fds: crate::fs::FdTable::new_std(),
        fs_base: 0,
    }));
    s.next_id = 1;
}

pub fn spawn<F: FnOnce() + Send + 'static>(f: F) -> u64 {
    let stack = vec![0u8; STACK_SIZE].into_boxed_slice();
    let top = (stack.as_ptr() as usize + STACK_SIZE) & !15;
    let sp = top - 8 * 8;
    unsafe {
        let p = sp as *mut usize;
        for i in 0..6 {
            p.add(i).write(0); // r15 r14 r13 r12 rbx rbp
        }
        p.add(6).write(task_trampoline as *const () as usize);
        p.add(7).write(0);
    }
    let mut task = Box::new(Task {
        id: 0,
        rsp: sp,
        state: State::Ready,
        entry: Some(Box::new(f)),
        stack: Some(stack),
        asp: None,
        fpu: FxArea::new(),
        parent: None,
        exit_code: 0,
        fds: crate::fs::FdTable::new_std(),
        fs_base: 0,
    });
    interrupts::without_interrupts(|| {
        let mut s = SCHED.lock();
        task.id = s.next_id;
        task.parent = Some(s.tasks[s.current].id);
        s.next_id += 1;
        let id = task.id;
        s.tasks.push(task);
        id
    })
}

/// Gắn address space cho task hiện tại và kích hoạt nó.
pub fn attach_address_space(asp: AddressSpace) {
    interrupts::without_interrupts(|| {
        let mut s = SCHED.lock();
        let c = s.current;
        s.tasks[c].asp = Some(asp);
        let p4 = s.tasks[c].asp.as_ref().unwrap().p4();
        addrspace::activate_p4(p4);
    });
}

pub fn yield_now() {
    interrupts::without_interrupts(|| {
        let mut grave = Vec::new();
        let sw = {
            let mut s = SCHED.lock();
            s.reap(&mut grave);
            let n = s.tasks.len();
            let cur = s.current;
            let next = (1..=n)
                .map(|k| (cur + k) % n)
                .find(|&i| s.tasks[i].state == State::Ready)
                .expect("khong con task nao");
            if next == cur {
                None
            } else {
                s.current = next;
                let old = &mut s.tasks[cur].rsp as *mut usize;
                let fpu = &mut *s.tasks[cur].fpu as *mut FxArea;
                let new = s.tasks[next].rsp;
                let cr3 = s.tasks[next].asp.as_ref().map(|a| a.p4());
                let kst = s.tasks[next].kstack_top();
                s.tasks[cur].fs_base = FsBase::read().as_u64(); // cất TLS của task sắp bị cắt
                let fsb = s.tasks[next].fs_base;
                Some((old, new, fpu, cr3, kst, fsb))
            }
        }; // nhả SCHED trước khi switch
        drop(grave); // giải phóng stack + frame của task chết

        if let Some((old, new, fpu, cr3, kst, fsb)) = sw {
            unsafe {
                fxsave(fpu);
                match cr3 {
                    Some(p4) => addrspace::activate_p4(p4),
                    None => addrspace::activate_kernel(),
                }
                if let Some(t) = kst {
                    gdt::set_kernel_stack(t);
                    sysarch::set_kernel_stack(t as usize);
                }
                FsBase::write(VirtAddr::new(fsb)); // TLS của task sắp chạy
                switch_context(old, new);
                fxrstor(fpu); // quay lại đây khi task này được chạy tiếp
            }
        }
    });
}

extern "C" fn task_trampoline() -> ! {
    let entry = interrupts::without_interrupts(|| {
        let mut s = SCHED.lock();
        let c = s.current;
        unsafe { fxrstor(&*s.tasks[c].fpu as *const FxArea) };
        s.tasks[c].entry.take().unwrap()
    });
    interrupts::enable();
    entry();
    exit()
}

pub fn exit() -> ! {
    exit_code(0)
}

pub fn exit_code(code: i64) -> ! {
    interrupts::without_interrupts(|| {
        let mut s = SCHED.lock();
        let c = s.current;
        s.tasks[c].exit_code = code;
        s.tasks[c].state = State::Dead;
    });
    loop {
        yield_now();
    }
}

pub fn task_count() -> usize {
    interrupts::without_interrupts(|| SCHED.lock().tasks.len())
}

static PREEMPT: AtomicBool = AtomicBool::new(false);

pub fn set_preempt(on: bool) {
    PREEMPT.store(on, Ordering::SeqCst);
}

/// Gọi từ timer handler, SAU khi đã gửi EOI.
pub fn tick() {
    if PREEMPT.load(Ordering::Relaxed) {
        yield_now();
    }
}

pub fn with_current_asp<R>(f: impl FnOnce(&mut AddressSpace) -> R) -> Option<R> {
    interrupts::without_interrupts(|| {
        let mut s = SCHED.lock();
        let c = s.current;
        s.tasks[c].asp.as_mut().map(f)
    })
}

/// Truy cập bảng fd của task hiện tại (ngắt tắt trong lúc giữ lock: closure phải ngắn, không chép sang user).
pub fn with_current_fds<R>(f: impl FnOnce(&mut crate::fs::FdTable) -> R) -> R {
    interrupts::without_interrupts(|| {
        let mut s = SCHED.lock();
        let c = s.current;
        f(&mut s.tasks[c].fds)
    })
}

/// Đặt FS base cho task hiện tại (ghi MSR + lưu vào task để lần chuyển task sau khôi phục đúng).
pub fn set_current_fs_base(v: u64) {
    interrupts::without_interrupts(|| {
        let mut s = SCHED.lock();
        let c = s.current;
        s.tasks[c].fs_base = v;
        FsBase::write(VirtAddr::new(v));
    });
}

/// Thay address space của task hiện tại (execve), kích hoạt cái mới, TRẢ LẠI cái cũ để caller
/// drop ngoài lock.
pub fn replace_address_space(asp: AddressSpace) -> Option<AddressSpace> {
    interrupts::without_interrupts(|| {
        let mut s = SCHED.lock();
        let c = s.current;
        let p4 = asp.p4();
        let old = s.tasks[c].asp.replace(asp);
        addrspace::activate_p4(p4);
        old
    })
}

pub fn set_current_fds(t: crate::fs::FdTable) {
    with_current_fds(|f| *f = t);
}

pub fn current_id() -> u64 {
    interrupts::without_interrupts(|| {
        let s = SCHED.lock();
        s.tasks[s.current].id
    })
}

pub const ECHILD: i64 = -10;

/// pid = -1: bất kỳ con. Ok((pid, exit_code)) hoặc Err(ECHILD) nếu không còn con.
pub fn wait4(pid: i64) -> Result<(u64, i64), i64> {
    loop {
        let r = interrupts::without_interrupts(|| {
            let mut s = SCHED.lock();
            let me = s.tasks[s.current].id;
            if let Some(i) = s
                .zombies
                .iter()
                .position(|z| z.1 == me && (pid == -1 || z.0 as i64 == pid))
            {
                let z = s.zombies.remove(i);
                return Some(Ok((z.0, z.2)));
            }
            let has_child = s
                .tasks
                .iter()
                .any(|t| t.parent == Some(me) && (pid == -1 || t.id as i64 == pid));
            if has_child { None } else { Some(Err(ECHILD)) }
        });
        if let Some(r) = r {
            return r;
        }
        yield_now();
    }
}
