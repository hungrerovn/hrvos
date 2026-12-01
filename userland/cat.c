#include <stdio.h>
#include <string.h>
int main(void) {
    FILE *f = fopen("/hello.txt", "r");
    if (!f) { puts("fopen fail"); return 1; }
    char buf[128];
    size_t n = fread(buf, 1, sizeof buf - 1, f);
    buf[n] = 0;
    printf("read %d bytes: %s", (int)n, buf);
    char w[5] = {0};
    if (fseek(f, 6, SEEK_SET) != 0 || fread(w, 1, 4, f) != 4) return 4;
    printf("seek: %s\n", w);
    fclose(f);
    FILE *g = fopen("/nope.txt", "r");
    if (g) return 2;
    if (strcmp(buf, "Hello from initrd\n") != 0) return 3;
    if (strcmp(w, "from") != 0) return 5;
    return 42;
}
