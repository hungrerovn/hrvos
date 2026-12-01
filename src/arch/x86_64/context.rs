core::arch::global_asm!(
    r#"
    .global switch_context
switch_context:
    push rbp
    push rbx
    push r12
    push r13
    push r14
    push r15
    mov [rdi], rsp
    mov rsp, rsi
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbx
    pop rbp
    ret
"#
);

extern "C" {
    /// Lưu rsp hiện tại vào *old_rsp, chuyển sang stack new_rsp.
    pub fn switch_context(old_rsp: *mut usize, new_rsp: usize);
}
