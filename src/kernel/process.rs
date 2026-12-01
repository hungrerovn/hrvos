use crate::kernel::sched;
use crate::mm::addrspace::AddressSpace;
use alloc::string::String;
use alloc::vec::Vec;
use ::x86_64::structures::paging::PageTableFlags as F;

#[repr(C, align(16))]
struct Aligned<T: ?Sized>(T);

static HELLO_ALIGNED: &Aligned<[u8]> = &Aligned(*include_bytes!("../../userland/hello.elf"));
pub static HELLO_ELF: &[u8] = &HELLO_ALIGNED.0;

static PRINTF_ALIGNED: &Aligned<[u8]> = &Aligned(*include_bytes!("../../userland/printf.elf"));
pub static PRINTF_ELF: &[u8] = &PRINTF_ALIGNED.0;

static MEM_ALIGNED: &Aligned<[u8]> = &Aligned(*include_bytes!("../../userland/mem.elf"));
pub static MEM_ELF: &[u8] = &MEM_ALIGNED.0;

static FORK_ALIGNED: &Aligned<[u8]> = &Aligned(*include_bytes!("../../userland/fork.elf"));
pub static FORK_ELF: &[u8] = &FORK_ALIGNED.0;

static CAT_ALIGNED: &Aligned<[u8]> = &Aligned(*include_bytes!("../../userland/cat.elf"));
pub static CAT_ELF: &[u8] = &CAT_ALIGNED.0;

static EXECER_ALIGNED: &Aligned<[u8]> = &Aligned(*include_bytes!("../../userland/execer.elf"));
pub static EXECER_ELF: &[u8] = &EXECER_ALIGNED.0;

static READLINE_ALIGNED: &Aligned<[u8]> = &Aligned(*include_bytes!("../../userland/readline.elf"));
pub static READLINE_ELF: &[u8] = &READLINE_ALIGNED.0;

static LSDIR_ALIGNED: &Aligned<[u8]> = &Aligned(*include_bytes!("../../userland/lsdir.elf"));
pub static LSDIR_ELF: &[u8] = &LSDIR_ALIGNED.0;

static BBLS_ALIGNED: &Aligned<[u8]> = &Aligned(*include_bytes!("../../userland/bbls.elf"));
pub static BBLS_ELF: &[u8] = &BBLS_ALIGNED.0;

const STACK_VA: u64 = 0x0000_7000_0000_0000;
const STACK_PAGES: u64 = 4;

/// Tạo process mới (1 task kernel riêng, sẽ nhảy vào ring 3).
pub fn spawn_elf(elf: &'static [u8]) -> u64 {
    sched::spawn(move || run_elf(elf))
}

fn run_elf(elf: &'static [u8]) -> ! {
    let argv = alloc::vec![String::from("hello")];
    let r = build_image(elf, &argv, &[]);
    drop(argv);
    let (asp, entry, sp) = match r {
        Ok(x) => x,
        Err(e) => {
            crate::println!("load ELF loi: {}", e);
            sched::exit()
        }
    };
    sched::attach_address_space(asp); // từ đây task sở hữu asp, thoát là bị dọn
    crate::println!("Chay ELF, entry={:#x}", entry);
    unsafe { crate::arch::x86_64::usermode::enter_usermode(entry, sp) }
}

/// Nạp ELF vào address space MỚI, dựng stack argc/argv/envp/auxv. Trả (asp, entry, rsp).
/// Lỗi thì asp mới tự bị drop, không đụng gì tới process đang chạy.
/// Chuỗi argv/envp + vector phải nằm gọn trong trang stack trên cùng.
pub fn build_image(
    elf: &[u8],
    argv: &[String],
    envp: &[String],
) -> Result<(AddressSpace, u64, u64), &'static str> {
    let off = crate::BOOT_INFO.get().unwrap().physical_memory_offset;
    let mut asp = AddressSpace::new();
    let info = crate::exec::load_ex(&mut asp, elf)?;
    let flags = F::PRESENT | F::WRITABLE | F::USER_ACCESSIBLE;
    asp.set_brk(info.brk);
    let mut top_frame = None;
    for i in 0..STACK_PAGES {
        top_frame = Some(asp.map_page(STACK_VA + i * 4096, flags));
    }

    let top = STACK_VA + STACK_PAGES * 4096;
    let page_base = top - 4096;
    let frame = top_frame.unwrap();
    let phys = |va: u64| (off + frame.start_address().as_u64() + (va - page_base)) as *mut u8;
    let rnd = top - 16;
    unsafe {
        for i in 0..16u8 {
            phys(rnd + i as u64).write(0xA5 ^ i);
        }
    }
    // chép chuỗi từ trên xuống; chừa >= 1 KiB cho vector con trỏ
    let put = |cur: &mut u64, s: &str| -> Result<u64, &'static str> {
        let need = s.len() as u64 + 1;
        if *cur < page_base + need + 1024 {
            return Err("argv/envp qua lon");
        }
        *cur -= need;
        for (i, b) in s.bytes().enumerate() {
            unsafe { phys(*cur + i as u64).write(b) };
        }
        unsafe { phys(*cur + s.len() as u64).write(0) };
        Ok(*cur)
    };
    let mut cur = rnd;
    let mut env_ptrs: Vec<u64> = Vec::new();
    for e in envp {
        env_ptrs.push(put(&mut cur, e)?);
    }
    let mut arg_ptrs: Vec<u64> = Vec::new();
    for a in argv {
        arg_ptrs.push(put(&mut cur, a)?);
    }
    cur &= !15;

    let mut v: Vec<u64> = Vec::new();
    v.push(argv.len() as u64);
    v.extend_from_slice(&arg_ptrs);
    v.push(0);
    v.extend_from_slice(&env_ptrs);
    v.push(0);
    for (k, x) in [
        (3, info.phdr),
        (4, info.phent),
        (5, info.phnum),
        (6, 4096),
        (9, info.entry),
        (25, rnd),
    ] {
        v.push(k);
        v.push(x);
    }
    v.push(0);
    v.push(0);
    let sp = (cur - 64 - v.len() as u64 * 8) & !15;
    if sp < page_base {
        return Err("stack khong du cho argv/envp");
    }
    for (i, x) in v.iter().enumerate() {
        unsafe { (phys(sp + i as u64 * 8) as *mut u64).write(*x) };
    }
    Ok((asp, info.entry, sp))
}

/// execve: dựng ảnh mới; chỉ khi thành công mới thay address space của task hiện tại.
/// Trả (entry, rsp) để caller nhảy vào ring 3 — mọi biến cục bộ phải hết sống trước đó.
pub fn exec_replace(
    elf: &[u8],
    argv: &[String],
    envp: &[String],
) -> Result<(u64, u64), &'static str> {
    let (asp, entry, sp) = build_image(elf, argv, envp)?;
    let old = sched::replace_address_space(asp);
    drop(old); // trả frame của ảnh cũ (CR3 đã chuyển sang cái mới)
    sched::set_current_fs_base(0); // TLS mới do musl tự đặt qua arch_prctl
    Ok((entry, sp))
}
