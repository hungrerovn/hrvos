import sys, os
root = sys.argv[1]

p = os.path.join(root, "src/syscall/mod.rs")
s = open(p).read()
if "const LOG_EXIT" not in s:
    a = "use crate::println;\n"
    assert a in s, "khong thay 'use crate::println;'"
    s = s.replace(a, a + '''
/// Công tắc log debug của kernel (false = im lặng).
const LOG_EXIT: bool = false; // "[process exit, code=N]" (xem mã thoát trong shell: `echo $?`)
const LOG_UNKNOWN: bool = true; // "[syscall N chua ho tro]"
const TRACE: bool = false; // in MỌI syscall (số + 3 tham số đầu), rất ồn
''', 1)

    a = 'println!("[process exit, code={}]", code);'
    assert a in s, "khong thay log process exit"
    s = s.replace(a, 'if LOG_EXIT {\n        println!("[process exit, code={}]", code);\n    }', 1)

    a = 'println!("[syscall {} chua ho tro]", nr);'
    assert a in s, "khong thay log syscall chua ho tro"
    s = s.replace(a, 'if LOG_UNKNOWN {\n                println!("[syscall {} chua ho tro]", nr);\n            }', 1)

    a = "        218 => 1,\n"
    assert a in s, "khong thay arm '218 => 1'"
    s = s.replace(a, a + "        40 => ENOSYS, // sendfile: busybox cat tự rơi về read/write, không cần log\n", 1)

    a = "pub fn syscall_dispatch5(nr: u64, a1: u64, a2: u64, a3: u64, a4: u64, a5: u64) -> i64 {\n"
    assert a in s, "khong thay syscall_dispatch5"
    s = s.replace(a, a + '    if TRACE {\n        println!("[sys {} {:#x} {:#x} {:#x}]", nr, a1, a2, a3);\n    }\n', 1)
    open(p, "w").write(s)

p = os.path.join(root, "src/arch/x86_64/idt.rs")
s = open(p).read()
blk = '''    if frame.code_segment & 3 == 3 && TICKS.load(Ordering::Relaxed) % 18 == 0 {
        crate::println!("[timer ngat tu RING 3, cs={:#x}]", frame.code_segment);
    }
'''
if blk in s:
    s = s.replace(blk, "", 1)
    open(p, "w").write(s)
else:
    print("(idt.rs: khong thay log timer, bo qua)")
print("OK")
