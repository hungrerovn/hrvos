#include <stdio.h>
#include <string.h>
#include <unistd.h>
int main(void) {
    char a[64], b[64];
    if (!isatty(0)) return 3;                 // ioctl TIOCGWINSZ phải thành công
    if (!fgets(a, sizeof a, stdin)) return 1; // dòng 1 từ TTY
    printf("got: %s", a);
    fflush(stdout);
    if (fgets(b, sizeof b, stdin)) return 2;  // Ctrl-D: EOF
    return strcmp(a, "ping\n") == 0 ? 42 : 4;
}
