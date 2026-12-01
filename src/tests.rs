use crate::arch::x86_64::idt::TICKS;
use crate::mm::{heap::HEAP_START, paging};
use crate::BOOT_INFO;
use alloc::{boxed::Box, string::String, vec::Vec};
use bootloader::bootinfo::MemoryRegionType;
use core::sync::atomic::Ordering;
use ::x86_64::structures::paging::{FrameAllocator, Translate};
use ::x86_64::VirtAddr;

// ---- GDT / IDT ----
#[test_case]
fn breakpoint_exception_returns() {
    ::x86_64::instructions::interrupts::int3();
}

// ---- PIC / timer ----
#[test_case]
fn timer_ticks_increase() {
    let t0 = TICKS.load(Ordering::Relaxed);
    while TICKS.load(Ordering::Relaxed) < t0 + 3 {
        unsafe { core::arch::asm!("hlt") }
    }
}

// ---- Frame allocator ----

#[test_case]
fn frame_allocator_gives_aligned_usable_frames() {
    use ::x86_64::structures::paging::FrameDeallocator;
    let bi = BOOT_INFO.get().unwrap();
    let mut g = crate::mm::bitmap::FRAMES.lock();
    let fa = g.as_mut().unwrap();
    let mut got = Vec::new();
    for _ in 0..16 {
        let f = fa.allocate_frame().unwrap();
        let a = f.start_address().as_u64();
        assert_eq!(a % 4096, 0);
        assert!(bi.memory_map.iter().any(|r| {
            r.region_type == MemoryRegionType::Usable
                && a >= r.range.start_addr()
                && a < r.range.end_addr()
        }));
        got.push(f);
    }
    for f in got {
        unsafe { fa.deallocate_frame(f) };
    }
}

// ---- Paging ----
#[test_case]
fn heap_is_mapped_and_garbage_is_not() {
    let bi = BOOT_INFO.get().unwrap();
    let mapper = unsafe { paging::init(VirtAddr::new(bi.physical_memory_offset)) };
    assert!(mapper.translate_addr(VirtAddr::new(HEAP_START as u64)).is_some());
    assert!(mapper.translate_addr(VirtAddr::new(0xdead_beef_000)).is_none());
}

// ---- Heap ----
#[test_case]
fn heap_box() {
    let b = Box::new(41);
    assert_eq!(*b + 1, 42);
}

#[test_case]
fn heap_vec() {
    let mut v = Vec::new();
    for i in 0..1000 {
        v.push(i);
    }
    assert_eq!(v.iter().sum::<i32>(), 499500);
}

#[test_case]
fn heap_string() {
    let mut s = String::from("Hello");
    s.push_str(" HrvOS");
    assert_eq!(s, "Hello HrvOS");
}

#[test_case]
fn heap_memory_is_reused_after_free() {
    // heap chỉ 1 MiB: nếu free hỏng thì vòng lặp này sẽ hết bộ nhớ
    for i in 0..10_000u64 {
        let b = Box::new([i; 16]);
        assert_eq!(b[0], i);
    }
}

#[test_case]
fn heap_long_lived_data_survives_churn() {
    let long = Box::new(1234u64);
    for i in 0..1000u64 {
        let _tmp = Box::new(i);
    }
    assert_eq!(*long, 1234);
}

#[test_case]
fn bitmap_free_then_alloc_reuses_frame() {
    use ::x86_64::structures::paging::FrameDeallocator;
    let mut g = crate::mm::bitmap::FRAMES.lock();
    let fa = g.as_mut().unwrap();
    let a = fa.allocate_frame().unwrap();
    let b = fa.allocate_frame().unwrap();
    assert_ne!(a, b);
    unsafe { fa.deallocate_frame(a) };
    assert_eq!(fa.allocate_frame().unwrap(), a);
    unsafe {
        fa.deallocate_frame(a);
        fa.deallocate_frame(b);
    }
}

#[test_case]
fn bitmap_frames_are_unique() {
    use ::x86_64::structures::paging::FrameDeallocator;
    let mut g = crate::mm::bitmap::FRAMES.lock();
    let fa = g.as_mut().unwrap();
    let mut got = Vec::new();
    let mut seen = alloc::collections::BTreeSet::new();
    for _ in 0..500 {
        let f = fa.allocate_frame().unwrap();
        assert!(seen.insert(f.start_address().as_u64()), "frame cap trung");
        got.push(f);
    }
    for f in got {
        unsafe { fa.deallocate_frame(f) };
    }
}

#[test_case]
fn bitmap_counts_are_consistent() {
    use ::x86_64::structures::paging::FrameDeallocator;
    let mut g = crate::mm::bitmap::FRAMES.lock();
    let fa = g.as_mut().unwrap();
    let before = fa.free_frames();
    let f = fa.allocate_frame().unwrap();
    assert_eq!(fa.free_frames(), before - 1);
    unsafe { fa.deallocate_frame(f) };
    assert_eq!(fa.free_frames(), before);
}


// ---- Scheduler ----
static LOG: spin::Mutex<Vec<u32>> = spin::Mutex::new(Vec::new());

fn worker_a() {
    for _ in 0..3 {
        LOG.lock().push(1);
        crate::kernel::sched::yield_now();
    }
}

fn worker_b() {
    for _ in 0..3 {
        LOG.lock().push(2);
        crate::kernel::sched::yield_now();
    }
}

#[test_case]
fn sched_tasks_interleave() {
    use crate::kernel::sched::{spawn, yield_now};
    LOG.lock().clear();
    spawn(worker_a);
    spawn(worker_b);
    for _ in 0..10 {
        yield_now();
    }
    assert_eq!(*LOG.lock(), alloc::vec![1, 2, 1, 2, 1, 2]);
}

fn noop() {}

#[test_case]
fn sched_dead_tasks_are_reaped() {
    use crate::kernel::sched::{spawn, task_count, yield_now};
    for _ in 0..10 {
        for _ in 0..4 {
            spawn(noop);
        }
        for _ in 0..6 {
            yield_now();
        }
    }
    for _ in 0..3 {
        yield_now();
    }
    assert_eq!(task_count(), 1); // chỉ còn kernel_main
}

// ---- Preemptive ----
static STOP: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
static CNT_A: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static CNT_B: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

fn spin_a() {
    while !STOP.load(Ordering::Relaxed) {
        CNT_A.fetch_add(1, Ordering::Relaxed);
    }
}
fn spin_b() {
    while !STOP.load(Ordering::Relaxed) {
        CNT_B.fetch_add(1, Ordering::Relaxed);
    }
}

#[test_case]
fn sched_preemption_without_yield() {
    use crate::kernel::sched::{set_preempt, spawn, yield_now};
    STOP.store(false, Ordering::SeqCst);
    spawn(spin_a);
    spawn(spin_b);
    set_preempt(true);
    // spin_a/spin_b không bao giờ yield: chỉ timer mới cắt được
    while CNT_A.load(Ordering::Relaxed) == 0 || CNT_B.load(Ordering::Relaxed) == 0 {
        unsafe { core::arch::asm!("hlt") }
    }
    set_preempt(false);
    STOP.store(true, Ordering::SeqCst);
    for _ in 0..6 {
        yield_now();
    }
    assert!(CNT_A.load(Ordering::Relaxed) > 0 && CNT_B.load(Ordering::Relaxed) > 0);
}

// ---- Syscall ----
#[test_case]
fn syscall_unknown_is_enosys() {
    assert_eq!(crate::syscall::syscall_dispatch(999, 0, 0, 0), -38);
}

#[test_case]
fn syscall_write_validates_args() {
    assert_eq!(crate::syscall::syscall_dispatch(1, 9, 0, 0), -9); // fd sai
    assert_eq!(crate::syscall::syscall_dispatch(1, 1, 0xffff_8000_0000_0000, 8), -14); // con trỏ kernel
}

// ---- Address space ----
#[test_case]
fn addrspace_isolated_and_switchable() {
    use crate::mm::addrspace::{activate_kernel, AddressSpace};
    use ::x86_64::structures::paging::PageTableFlags as F;
    let va = 0x0000_5555_0000_0000u64;
    let p = va as *mut u64;
    let mut a = AddressSpace::new();
    let mut b = AddressSpace::new();
    a.map_page(va, F::PRESENT | F::WRITABLE);
    b.map_page(va, F::PRESENT | F::WRITABLE);
    unsafe {
        a.activate();
        p.write_volatile(111);
        b.activate();
        p.write_volatile(222);
        a.activate();
        assert_eq!(p.read_volatile(), 111);
        b.activate();
        assert_eq!(p.read_volatile(), 222);
    }
    activate_kernel();
    // kernel không thấy trang của process
    let bi = BOOT_INFO.get().unwrap();
    let m = unsafe { paging::init(VirtAddr::new(bi.physical_memory_offset)) };
    assert!(m.translate_addr(VirtAddr::new(va)).is_none());
}

// ---- ELF loader ----
#[test_case]
fn elf_loads_and_rejects_garbage() {
    use crate::mm::addrspace::AddressSpace;
    let mut a = AddressSpace::new();
    let entry = crate::exec::load(&mut a, crate::kernel::process::HELLO_ELF).unwrap();
    assert!(entry >= 0x5555_0000_0000 && entry < 0x5556_0000_0000);
    assert!(crate::exec::load(&mut a, &[1, 2, 3, 4]).is_err());
    assert!(crate::exec::load(&mut a, &crate::kernel::process::HELLO_ELF[..60]).is_err());
}

#[test_case]
fn elf_musl_static_loads_at_low_addr() {
    let mut a = crate::mm::addrspace::AddressSpace::new();
    let i = crate::exec::load_ex(&mut a, crate::kernel::process::PRINTF_ELF).unwrap();
    assert!(i.entry >= 0x400000 && i.entry < 0x500000);
    assert!(i.phdr >= 0x400000 && i.phnum > 0 && i.phent == 56);
}

// ---- Nợ kỹ thuật ----
use core::sync::atomic::AtomicU32;

#[test_case]
fn syscall_write_rejects_unmapped_user_ptr() {
    // nửa user hợp lệ về số học nhưng chưa map trang nào
    assert_eq!(crate::syscall::syscall_dispatch(1, 1, 0x1234_0000, 8), -14);
}

fn set_xmm0(v: u32) {
    unsafe { core::arch::asm!(".byte 0x66,0x0f,0x6e,0xc0", in("eax") v) } // movd xmm0, eax
}
fn get_xmm0() -> u32 {
    let r: u32;
    unsafe { core::arch::asm!(".byte 0x66,0x0f,0x7e,0xc0", out("eax") r) } // movd eax, xmm0
    r
}

static FPU_BAD: AtomicU32 = AtomicU32::new(0);
static FPU_DONE: AtomicU32 = AtomicU32::new(0);

fn fpu_worker(v: u32) {
    set_xmm0(v);
    for _ in 0..5 {
        crate::kernel::sched::yield_now();
        if get_xmm0() != v {
            FPU_BAD.fetch_add(1, Ordering::SeqCst);
        }
    }
    FPU_DONE.fetch_add(1, Ordering::SeqCst);
}

#[test_case]
fn sched_fpu_state_is_per_task() {
    use crate::kernel::sched::{spawn, yield_now};
    spawn(|| fpu_worker(0x1111));
    spawn(|| fpu_worker(0x2222));
    set_xmm0(0x3333);
    for _ in 0..20 {
        yield_now();
        assert_eq!(get_xmm0(), 0x3333);
    }
    assert_eq!(FPU_DONE.load(Ordering::SeqCst), 2);
    assert_eq!(FPU_BAD.load(Ordering::SeqCst), 0);
}

#[test_case]
fn process_exit_frees_everything() {
    use crate::kernel::sched::{task_count, yield_now};
    let free = || crate::mm::bitmap::FRAMES.lock().as_ref().unwrap().free_frames();
    let before = free();
    crate::kernel::process::spawn_elf(crate::kernel::process::HELLO_ELF);
    for _ in 0..10 {
        yield_now();
    }
    assert_eq!(task_count(), 1); // task chết đã bị dọn
    assert_eq!(free(), before); // không rò frame nào
}

// ---- brk / mmap ----
#[test_case]
fn mm_brk_mmap_munmap() {
    use crate::mm::addrspace::{activate_kernel, AddressSpace};
    let free = || crate::mm::bitmap::FRAMES.lock().as_ref().unwrap().free_frames();
    let mut a = AddressSpace::new();
    let start = 0x0000_5000_0000_0000u64;
    a.set_brk(start);
    assert_eq!(a.brk(0), start);
    assert_eq!(a.brk(start + 10000), start + 10000);
    let m1 = a.mmap_anon(8192).unwrap();
    let m2 = a.mmap_anon(4096).unwrap();
    assert!(m2 >= m1 + 8192);
    unsafe {
        a.activate();
        (start as *mut u64).write_volatile(7);
        ((start + 9992) as *mut u64).write_volatile(8);
        (m1 as *mut u64).write_volatile(1);
        ((m1 + 4096) as *mut u64).write_volatile(2);
        assert_eq!((start as *mut u64).read_volatile(), 7);
        assert_eq!(((start + 9992) as *mut u64).read_volatile(), 8);
        assert_eq!(((m1 + 4096) as *mut u64).read_volatile(), 2);
    }
    activate_kernel();
    a.munmap(m1, 8192);
    let f1 = free();
    let m3 = a.mmap_anon(8192).unwrap();
    a.munmap(m3, 8192);
    assert_eq!(free(), f1); // munmap trả đủ frame
    assert_eq!(a.brk(start - 1), start + 10000); // ngoài khoảng: giữ nguyên
}

#[test_case]
fn syscall_getpid_and_mmap_reject() {
    assert_eq!(crate::syscall::syscall_dispatch(39, 0, 0, 0), 0); // kernel_main = task 0
    assert_eq!(crate::syscall::syscall_dispatch(11, 1, 4096, 0), -22); // addr không căn trang
}

// ---- Cha/con, zombie, wait4 ----
#[test_case]
fn sched_wait4_collects_exit_codes() {
    use crate::kernel::sched::{exit_code, spawn, wait4};
    while wait4(-1).is_ok() {} // dọn zombie của các test trước
    let c = spawn(|| exit_code(7));
    assert_eq!(wait4(c as i64), Ok((c, 7)));
    assert_eq!(wait4(c as i64), Err(-10)); // thu rồi thì hết

    let a = spawn(|| exit_code(1));
    let b = spawn(|| exit_code(2));
    let d = spawn(|| exit_code(3));
    let mut sum = 0;
    let mut pids = alloc::vec::Vec::new();
    for _ in 0..3 {
        let (p, code) = wait4(-1).unwrap();
        pids.push(p);
        sum += code;
    }
    pids.sort();
    assert_eq!(pids, alloc::vec![a, b, d]);
    assert_eq!(sum, 6);
    assert_eq!(wait4(-1), Err(-10));
}

#[test_case]
fn sched_nested_wait() {
    use crate::kernel::sched::{exit_code, spawn, wait4};
    while wait4(-1).is_ok() {}
    let mid = spawn(|| {
        let g = spawn(|| exit_code(5));
        let (_, c) = wait4(g as i64).unwrap();
        exit_code(c + 10)
    });
    assert_eq!(wait4(mid as i64), Ok((mid, 15)));
}

// ---- fork address space ----
#[test_case]
fn addrspace_fork_copies_and_isolates() {
    use crate::mm::addrspace::{activate_kernel, AddressSpace};
    let free = || crate::mm::bitmap::FRAMES.lock().as_ref().unwrap().free_frames();
    let start = 0x0000_5000_0000_0000u64;
    let mut a = AddressSpace::new();
    a.set_brk(start);
    a.brk(start + 8192);
    let m = a.mmap_anon(4096).unwrap();
    unsafe {
        a.activate();
        (start as *mut u64).write_volatile(111);
        ((start + 4096) as *mut u64).write_volatile(222);
        (m as *mut u64).write_volatile(333);
    }
    activate_kernel();

    let before = free();
    let b = a.fork();
    assert!(free() < before); // con tốn frame thật
    unsafe {
        b.activate();
        // con thấy đúng dữ liệu của cha
        assert_eq!((start as *mut u64).read_volatile(), 111);
        assert_eq!(((start + 4096) as *mut u64).read_volatile(), 222);
        assert_eq!((m as *mut u64).read_volatile(), 333);
        // con sửa, cha không bị ảnh hưởng
        (start as *mut u64).write_volatile(999);
        a.activate();
        assert_eq!((start as *mut u64).read_volatile(), 111);
        // cha sửa, con không bị ảnh hưởng
        (m as *mut u64).write_volatile(444);
        b.activate();
        assert_eq!((start as *mut u64).read_volatile(), 999);
        assert_eq!((m as *mut u64).read_volatile(), 333);
    }
    activate_kernel();
    drop(b);
    assert_eq!(free(), before); // drop con trả đủ frame
}

#[test_case]
fn process_fork_wait_end_to_end() {
    use crate::kernel::sched::wait4;
    while wait4(-1).is_ok() {}
    let free = || crate::mm::bitmap::FRAMES.lock().as_ref().unwrap().free_frames();
    let before = free();
    let p = crate::kernel::process::spawn_elf(crate::kernel::process::FORK_ELF);
    assert_eq!(wait4(p as i64), Ok((p, 42))); // 42 = cha tự kiểm tra x, pid, exit code con
    assert_eq!(free(), before); // cha và con đều dọn sạch frame
}

// ---- initrd + fd ----
#[test_case]
fn initrd_lookup_finds_file() {
    assert_eq!(crate::fs::lookup("/hello.txt"), Some(&b"Hello from initrd\n"[..]));
    assert_eq!(crate::fs::lookup("hello.txt"), Some(&b"Hello from initrd\n"[..]));
    assert_eq!(crate::fs::lookup("./hello.txt"), Some(&b"Hello from initrd\n"[..]));
    assert_eq!(crate::fs::lookup("/nope"), None);
}

#[test_case]
fn tar_parser_handles_dirs_and_padding() {
    fn entry(tar: &mut Vec<u8>, name: &str, typ: u8, data: &[u8]) {
        let mut h = [0u8; 512];
        h[..name.len()].copy_from_slice(name.as_bytes());
        let size = alloc::format!("{:011o}\0", data.len());
        h[124..136].copy_from_slice(size.as_bytes());
        h[156] = typ;
        tar.extend_from_slice(&h);
        tar.extend_from_slice(data);
        tar.resize(tar.len().div_ceil(512) * 512, 0);
    }
    let mut tar = Vec::new();
    entry(&mut tar, "d/", b'5', b"");
    entry(&mut tar, "d/a.txt", b'0', b"hello");
    entry(&mut tar, "d/b.txt", b'0', &[7u8; 600]); // vượt 1 block
    entry(&mut tar, "c.txt", b'0', b"xyz");
    tar.resize(tar.len() + 1024, 0);
    let tar: &'static [u8] = Box::leak(tar.into_boxed_slice());
    assert_eq!(crate::fs::lookup_in(tar, "/d/a.txt"), Some(&b"hello"[..]));
    assert_eq!(crate::fs::lookup_in(tar, "d/b.txt").unwrap().len(), 600);
    assert_eq!(crate::fs::lookup_in(tar, "c.txt"), Some(&b"xyz"[..]));
    assert_eq!(crate::fs::lookup_in(tar, "d/"), None); // thư mục không phải file thường
}

#[test_case]
fn fdtable_open_read_seek_close() {
    use crate::fs::FdTable;
    let mut t = FdTable::new_std();
    assert_eq!(t.open("/nope", 0), -2);
    assert_eq!(t.open("/hello.txt", 1), -30); // O_WRONLY: initrd chỉ đọc
    let fd = t.open("/hello.txt", 0);
    assert_eq!(fd, 3); // sau stdin/stdout/stderr
    assert_eq!(t.read_slice(fd as u64, 5), Ok(&b"Hello"[..]));
    assert_eq!(t.read_slice(fd as u64, 100), Ok(&b" from initrd\n"[..]));
    assert_eq!(t.read_slice(fd as u64, 100), Ok(&b""[..])); // EOF
    assert_eq!(t.lseek(fd as u64, 6, 0), 6);
    assert_eq!(t.read_slice(fd as u64, 4), Ok(&b"from"[..]));
    assert_eq!(t.lseek(fd as u64, -3, 1), 7);
    assert_eq!(t.lseek(fd as u64, 0, 2), 18);
    assert_eq!(t.lseek(fd as u64, -1, 0), -22);
    assert_eq!(t.stat_info(fd as u64), Ok((0o100444, 18)));
    assert_eq!(t.lseek(1, 0, 0), -29); // console: ESPIPE
    assert_eq!(t.close(fd as u64), 0);
    assert_eq!(t.close(fd as u64), -9);
    assert_eq!(t.open("/hello.txt", 0), 3); // slot được tái dùng
}

#[test_case]
fn process_reads_initrd_end_to_end() {
    use crate::kernel::sched::wait4;
    while wait4(-1).is_ok() {}
    let free = || crate::mm::bitmap::FRAMES.lock().as_ref().unwrap().free_frames();
    let before = free();
    let p = crate::kernel::process::spawn_elf(crate::kernel::process::CAT_ELF);
    assert_eq!(wait4(p as i64), Ok((p, 42))); // 42 = fopen/fread/fseek/fclose đều đúng
    assert_eq!(free(), before);
}

// ---- FS base riêng mỗi task + execve ----
#[test_case]
fn sched_fs_base_is_per_task() {
    use crate::kernel::sched::{exit_code, set_current_fs_base, spawn, wait4, yield_now};
    use ::x86_64::registers::model_specific::FsBase;
    while wait4(-1).is_ok() {}
    let mk = |v: u64| {
        spawn(move || {
            set_current_fs_base(v);
            for _ in 0..5 {
                yield_now();
            }
            let ok = FsBase::read().as_u64() == v;
            exit_code(if ok { 0 } else { 1 })
        })
    };
    let a = mk(0x1000);
    let b = mk(0x2000);
    assert_eq!(wait4(a as i64), Ok((a, 0)));
    assert_eq!(wait4(b as i64), Ok((b, 0)));
}

#[test_case]
fn initrd_elf_is_aligned() {
    let f = crate::fs::lookup("/args.elf").unwrap();
    assert_eq!(f.as_ptr() as usize % 16, 0);
    assert_eq!(&f[..4], b"\x7fELF");
}

#[test_case]
fn process_fork_exec_end_to_end() {
    use crate::kernel::sched::wait4;
    while wait4(-1).is_ok() {}
    let free = || crate::mm::bitmap::FRAMES.lock().as_ref().unwrap().free_frames();
    let before = free();
    let p = crate::kernel::process::spawn_elf(crate::kernel::process::EXECER_ELF);
    // 42 = con execve /args.elf với argv={"args","x"}, envp={"A=1"} và args.elf tự kiểm tra đúng
    assert_eq!(wait4(p as i64), Ok((p, 42)));
    assert_eq!(free(), before); // ảnh cũ của con được trả khi exec, không rò frame
}

// ---- TTY / stdin ----
#[test_case]
fn tty_canonical_line_editing() {
    use crate::drivers::tty;
    for &b in b"abX" {
        tty::push_byte(b);
    }
    tty::push_byte(0x7f); // xoá X
    tty::push_byte(b'c');
    assert_eq!(tty::available(), 0); // chưa Enter: chưa đọc được gì
    tty::push_byte(b'\r'); // ICRNL
    assert_eq!(tty::available(), 4);
    assert_eq!(tty::read(100), b"abc\n".to_vec());
    // hai dòng liền nhau: mỗi read chỉ trả một dòng
    for &b in b"x\ny\n" {
        tty::push_byte(b);
    }
    assert_eq!(tty::read(100), b"x\n".to_vec());
    assert_eq!(tty::read(100), b"y\n".to_vec());
}

#[test_case]
fn tty_ctrl_d_gives_eof_once() {
    use crate::drivers::tty;
    tty::push_byte(0x04);
    assert_eq!(tty::read(10), Vec::<u8>::new()); // EOF
    tty::push_byte(b'k');
    tty::push_byte(0x04); // giữa dòng: đẩy phần đã gõ, không phải EOF
    assert_eq!(tty::read(10), b"k".to_vec());
}

#[test_case]
fn tty_raw_mode_delivers_immediately() {
    use crate::drivers::tty;
    tty::set_modes(false, false);
    tty::push_byte(b'q');
    assert_eq!(tty::available(), 1);
    assert_eq!(tty::read(10), b"q".to_vec());
    tty::set_modes(true, true);
    assert_eq!(tty::modes(), (true, true));
}

#[test_case]
fn process_reads_stdin_end_to_end() {
    use crate::kernel::sched::wait4;
    while wait4(-1).is_ok() {}
    let free = || crate::mm::bitmap::FRAMES.lock().as_ref().unwrap().free_frames();
    let before = free();
    for &b in b"ping\r" {
        crate::drivers::tty::push_byte(b);
    }
    crate::drivers::tty::push_byte(0x04); // dòng 2: Ctrl-D = EOF
    let p = crate::kernel::process::spawn_elf(crate::kernel::process::READLINE_ELF);
    assert_eq!(wait4(p as i64), Ok((p, 42)));
    assert_eq!(free(), before);
}

// ---- thư mục / cwd / stat ----
fn build_tar(entries: &[(&str, u8, &[u8])]) -> &'static [u8] {
    let mut tar: Vec<u8> = Vec::new();
    for (name, typ, data) in entries {
        let mut h = [0u8; 512];
        h[..name.len()].copy_from_slice(name.as_bytes());
        let size = alloc::format!("{:011o}\0", data.len());
        h[124..136].copy_from_slice(size.as_bytes());
        h[156] = *typ;
        tar.extend_from_slice(&h);
        tar.extend_from_slice(data);
        tar.resize(tar.len().div_ceil(512) * 512, 0);
    }
    tar.resize(tar.len() + 1024, 0);
    Box::leak(tar.into_boxed_slice())
}

#[test_case]
fn fs_resolve_paths() {
    use crate::fs::resolve;
    assert_eq!(resolve("/", "a/../b/./c"), "/b/c");
    assert_eq!(resolve("/d", "x"), "/d/x");
    assert_eq!(resolve("/d", "/x"), "/x");
    assert_eq!(resolve("/d/e", ".."), "/d");
    assert_eq!(resolve("/", "../.."), "/"); // ".." ở gốc đứng yên
    assert_eq!(resolve("/d", "."), "/d");
    assert_eq!(resolve("/", ""), "/");
}

#[test_case]
fn fs_stat_and_list_dir() {
    use crate::fs::{list_dir_in, stat_in};
    let tar = build_tar(&[
        ("d/", b'5', b""),
        ("d/a.txt", b'0', b"hello"),
        ("d/sub/b.txt", b'0', b"xy"), // d/sub không có entry riêng: thư mục ngầm
        ("c.txt", b'0', b"xyz"),
    ]);
    assert_eq!(stat_in(tar, "/"), Some((0o040555, 0)));
    assert_eq!(stat_in(tar, "/d"), Some((0o040555, 0)));
    assert_eq!(stat_in(tar, "/d/sub"), Some((0o040555, 0)));
    assert_eq!(stat_in(tar, "/d/a.txt"), Some((0o100444, 5)));
    assert_eq!(stat_in(tar, "/nope"), None);
    assert_eq!(stat_in(tar, "/d/a"), None); // tiền tố chuỗi không phải thư mục cha
    let names = |p: &str| -> Vec<(String, bool)> { list_dir_in(tar, p).unwrap() };
    let s = |n: &str, d: bool| (String::from(n), d);
    assert_eq!(names("/"), alloc::vec![s(".", true), s("..", true), s("c.txt", false), s("d", true)]);
    assert_eq!(names("/d"), alloc::vec![s(".", true), s("..", true), s("a.txt", false), s("sub", true)]);
    assert_eq!(names("/d/sub"), alloc::vec![s(".", true), s("..", true), s("b.txt", false)]);
    assert!(list_dir_in(tar, "/c.txt").is_none()); // file thì không liệt kê được
    assert!(list_dir_in(tar, "/nope").is_none());
}

#[test_case]
fn fdtable_dirs_and_cwd() {
    use crate::fs::FdTable;
    let mut t = FdTable::new_std();
    assert_eq!(t.cwd(), "/");
    let d = t.open("/bin", 0o200000); // O_DIRECTORY
    assert!(d >= 3);
    assert_eq!(t.read_slice(d as u64, 10), Err(-21)); // EISDIR
    assert_eq!(t.stat_info(d as u64), Ok((0o040555, 0)));
    assert_eq!(t.open("/bin", 1), -21); // ghi vào thư mục
    assert_eq!(t.open("/hello.txt", 0o200000), -20); // ENOTDIR
    assert_eq!(t.dir_state(d as u64), Ok((String::from("/bin"), 0)));
    t.dir_set_pos(d as u64, 2);
    assert_eq!(t.dir_state(d as u64), Ok((String::from("/bin"), 2)));
    assert_eq!(t.lseek(d as u64, 0, 0), 0); // rewinddir
    assert_eq!(t.dir_state(d as u64), Ok((String::from("/bin"), 0)));
    assert_eq!(t.chdir("/bin"), 0);
    assert_eq!(t.cwd(), "/bin");
    assert_eq!(t.stat_path("tool.txt"), Some((0o100444, 5))); // tương đối theo cwd
    let f = t.open("tool.txt", 0);
    assert_eq!(t.read_slice(f as u64, 10), Ok(&b"tool\n"[..]));
    assert_eq!(t.chdir("/hello.txt"), -20);
    assert_eq!(t.chdir("/nope"), -2);
    assert_eq!(t.chdir(".."), 0);
    assert_eq!(t.cwd(), "/");
}

#[test_case]
fn process_ls_syscalls_end_to_end() {
    use crate::kernel::sched::wait4;
    while wait4(-1).is_ok() {}
    let free = || crate::mm::bitmap::FRAMES.lock().as_ref().unwrap().free_frames();
    let before = free();
    let p = crate::kernel::process::spawn_elf(crate::kernel::process::LSDIR_ELF);
    // 42 = opendir/readdir/stat/getcwd/chdir/uname/clock_gettime/access đều đúng
    assert_eq!(wait4(p as i64), Ok((p, 42)));
    assert_eq!(free(), before);
}

#[test_case]
fn pipe_basic_counts_and_eof() {
    use crate::fs::FdTable;
    let mut t = FdTable::new_std();
    let (r, w) = t.pipe(false).unwrap();
    assert!(r >= 3 && w == r + 1);
    let (p, is_w) = t.pipe_of(w as u64).unwrap();
    assert!(is_w);
    p.buf.lock().extend(b"abc".iter().copied());
    // nhân đôi đầu ghi rồi đóng bản gốc: vẫn còn 1 writer
    let w2 = t.dup_min(w as u64, 10);
    assert!(w2 >= 10);
    assert_eq!(t.close(w as u64), 0);
    assert_eq!(p.writers.load(Ordering::SeqCst), 1);
    assert_eq!(t.close(w2 as u64), 0);
    assert_eq!(p.writers.load(Ordering::SeqCst), 0); // hết writer: reader sẽ thấy EOF sau khi đọc hết "abc"
    assert_eq!(t.stat_info(r as u64), Ok((0o010600, 0)));
    assert_eq!(t.lseek(r as u64, 0, 0), -29); // ESPIPE
    // fork (clone bảng) tăng bộ đếm, drop bảng giảm
    let t2 = t.clone();
    assert_eq!(p.readers.load(Ordering::SeqCst), 2);
    drop(t2);
    assert_eq!(p.readers.load(Ordering::SeqCst), 1);
    assert_eq!(t.close(r as u64), 0);
    assert_eq!(p.readers.load(Ordering::SeqCst), 0); // writer sau đó nhận EPIPE
}

#[test_case]
fn fdtable_cloexec_closes_on_exec() {
    use crate::fs::FdTable;
    let mut t = FdTable::new_std();
    let (r, w) = t.pipe(true).unwrap();
    let keep = t.dup_min_x(0, 20, false);
    let ce = t.dup_min_x(0, 30, true);
    assert!(keep >= 20 && ce >= 30);
    assert!(t.get_cloexec(r as u64) && t.get_cloexec(ce as u64) && !t.get_cloexec(keep as u64));
    let closed = t.close_cloexec();
    assert_eq!(closed.len(), 3);
    assert!(!t.exists(r as u64) && !t.exists(w as u64) && !t.exists(ce as u64));
    assert!(t.exists(keep as u64));
    // đóng rồi mở lại fd cũ thì cờ cloexec không còn dính
    assert_eq!(t.dup2_x(0, r as u64, false), r);
    assert!(!t.get_cloexec(r as u64));
}
