use super::gdt;

/// Nhảy vào ring 3 tại `rip` với stack `rsp`. Không bao giờ quay lại.
pub unsafe fn enter_usermode(rip: u64, rsp: u64) -> ! {
    let s = gdt::selectors();
    let cs = s.ucode.0 as u64; // đã mang RPL=3
    let ss = s.udata.0 as u64;
    let rflags: u64 = 0x202; // IF=1 (bit 9) + bit 1 bắt buộc
    core::arch::asm!(
        "push {ss}",
        "push {rsp}",
        "push {rflags}",
        "push {cs}",
        "push {rip}",
        "iretq",
        ss = in(reg) ss,
        rsp = in(reg) rsp,
        rflags = in(reg) rflags,
        cs = in(reg) cs,
        rip = in(reg) rip,
        options(noreturn)
    );
}
