#include <unistd.h>
int main(void) {
    char *av[] = {"busybox", "ash", 0};
    char *ev[] = {"PATH=/bin:/", "HOME=/", "PS1=hrvos# ", 0};
    execve("/bin/busybox", av, ev);
    _exit(99); // execve lỗi
}
