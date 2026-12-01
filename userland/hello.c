static long sys3(long n, long a, long b, long c) {
    long r;
    __asm__ volatile("syscall" : "=a"(r) : "a"(n), "D"(a), "S"(b), "d"(c) : "rcx", "r11", "memory");
    return r;
}

static const char ok[] = "Hello from a real ELF! (.data/.bss OK)\n";
static const char bad[] = "ELF loader sai .data/.bss!\n";
int counter = 5;      /* .data */
char buf[8192];       /* .bss, phai bang 0 */

void _start(void) {
    int good = (counter == 5) && (buf[0] == 0) && (buf[8191] == 0);
    if (good) sys3(1, 1, (long)ok, sizeof ok - 1);
    else      sys3(1, 1, (long)bad, sizeof bad - 1);
    sys3(60, good ? 0 : 1, 0, 0);
    for (;;) {}
}
