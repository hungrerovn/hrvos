#include <stdio.h>
#include <stdlib.h>
#include <string.h>
int main(int argc, char **argv) {
    const char *a = getenv("A");
    printf("args: argc=%d argv1=%s A=%s\n", argc, argc > 1 ? argv[1] : "(none)", a ? a : "(null)");
    return (argc == 2 && !strcmp(argv[0], "args") && !strcmp(argv[1], "x") && a && !strcmp(a, "1")) ? 42 : 1;
}
