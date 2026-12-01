#![allow(dead_code)]
use crate::arch::x86_64::context::switch_context;
use alloc::{boxed::Box, vec, vec::Vec};
use spin::Mutex;
use ::x86_64::instructions::interrupts;

const STACK_SIZE: usize = 16 * 1024;

#[derive(PartialEq, Clone, Copy)]
enum State {
    Ready,
    Dead,
}

struct Task {
    id: u64,
    rsp: usize,
    state: State,
    entry: Option<fn()>,
    _stack: Option<Box<[u8]>>, // task 0 (kernel_main) dùng stack của bootloader
}

struct Scheduler {
    tasks: Vec<Box<Task>>,
    current: usize,
    next_id: u64,
}

static SCHED: Mutex<Scheduler> = Mutex::new(Scheduler { tasks: Vec::new(), current: 0, next_id: 0 });

impl Scheduler {
    fn reap(&mut self) {
        let cur_id = self.tasks[self.current].id;
        self.tasks.retain(|t| t.state != State::Dead || t.id == cur_id);
        self.current = self.tasks.iter().position(|t| t.id == cur_id).unwrap();
    }
}

/// Gọi sau khi heap sẵn sàng: biến kernel_main thành task 0.
pub fn init() {
    let mut s = SCHED.lock();
    s.tasks.push(Box::new(Task { id: 0, rsp: 0, state: State::Ready, entry: None, _stack: None }));
    s.next_id = 1;
}

pub fn spawn(entry: fn()) {
    let stack = vec![0u8; STACK_SIZE].into_boxed_slice();
    let top = (stack.as_ptr() as usize + STACK_SIZE) & !15;
    let sp = top - 8 * 8;
    unsafe {
        let p = sp as *mut usize;
        for i in 0..6 {
            p.add(i).write(0); // r15 r14 r13 r12 rbx rbp
        }
        p.add(6).write(task_trampoline as *const () as usize); // địa chỉ `ret` nhảy tới
        p.add(7).write(0); // return address giả của trampoline
    }
    interrupts::without_interrupts(|| {
        let mut s = SCHED.lock();
        let id = s.next_id;
        s.next_id += 1;
        s.tasks.push(Box::new(Task { id, rsp: sp, state: State::Ready, entry: Some(entry), _stack: Some(stack) }));
    });
}

pub fn yield_now() {
    interrupts::without_interrupts(|| {
        let (old, new) = {
            let mut s = SCHED.lock();
            s.reap();
            let n = s.tasks.len();
            let cur = s.current;
            let next = (1..=n)
                .map(|k| (cur + k) % n)
                .find(|&i| s.tasks[i].state == State::Ready)
                .expect("khong con task nao");
            if next == cur {
                return;
            }
            s.current = next;
            let old = &mut s.tasks[cur].rsp as *mut usize;
            let new = s.tasks[next].rsp;
            (old, new)
        }; // lock được nhả TRƯỚC khi switch
        unsafe { switch_context(old, new) };
    });
}

extern "C" fn task_trampoline() -> ! {
    let entry = {
        let s = SCHED.lock();
        s.tasks[s.current].entry.unwrap()
    };
    interrupts::enable(); // task mới bắt đầu giữa without_interrupts nên ngắt đang tắt
    entry();
    exit()
}

fn exit() -> ! {
    interrupts::without_interrupts(|| {
        let mut s = SCHED.lock();
        let c = s.current;
        s.tasks[c].state = State::Dead;
    });
    loop {
        yield_now();
    }
}

pub fn task_count() -> usize {
    interrupts::without_interrupts(|| SCHED.lock().tasks.len())
}

static PREEMPT: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

pub fn set_preempt(on: bool) {
    PREEMPT.store(on, core::sync::atomic::Ordering::SeqCst);
}

/// Gọi từ timer handler, SAU khi đã gửi EOI.
pub fn tick() {
    if PREEMPT.load(core::sync::atomic::Ordering::Relaxed) {
        yield_now();
    }
}
