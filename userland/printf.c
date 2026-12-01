#include <stdio.h>
int main(int argc, char **argv) {
    printf("Hello from musl printf! argc=%d argv0=%s\n", argc, argv[0]);
    return 0;
}
