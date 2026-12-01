#include <stdio.h>
#include <unistd.h>
#include <sys/wait.h>
int main(void) {
    int x = 10;
    pid_t p = fork();
    if (p == 0) {
        x += 5;
        printf("child:  pid=%d x=%d\n", (int)getpid(), x);
        fflush(stdout);
        _exit(7);
    }
    int st = 0;
    pid_t w = wait(&st);
    printf("parent: child=%d waited=%d exit=%d x=%d\n",
           (int)p, (int)w, WEXITSTATUS(st), x);
    fflush(stdout);
    return (w == p && WIFEXITED(st) && WEXITSTATUS(st) == 7 && x == 10) ? 42 : 1;
}
