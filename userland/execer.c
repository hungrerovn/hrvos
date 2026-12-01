#include <stdio.h>
#include <unistd.h>
#include <sys/wait.h>
int main(void) {
    pid_t p = fork();
    if (p == 0) {
        char *av[] = {"args", "x", 0};
        char *ev[] = {"A=1", 0};
        execve("/args.elf", av, ev);
        _exit(99); // execve lỗi
    }
    int st = 0;
    pid_t w = wait(&st);
    printf("execer: child=%d waited=%d status=%d\n", (int)p, (int)w, WIFEXITED(st) ? WEXITSTATUS(st) : -1);
    fflush(stdout);
    return (w == p && WIFEXITED(st) && WEXITSTATUS(st) == 42) ? 42 : 1;
}
