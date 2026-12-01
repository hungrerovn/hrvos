#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
int main(void) {
    char *a = malloc(100);
    strcpy(a, "small malloc ok");
    size_t n = 1 << 20;
    char *b = malloc(n);
    memset(b, 'x', n);
    int ok = b[0] == 'x' && b[n - 1] == 'x';
    printf("%s | big(1MiB) %s | pid=%d\n", a, ok ? "ok" : "BAD", (int)getpid());
    free(b);
    free(a);
    return 0;
}
