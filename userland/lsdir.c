#include <dirent.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/utsname.h>
#include <time.h>
#include <unistd.h>

static int has(const char *dir, const char *name, int *is_dir) {
    DIR *d = opendir(dir);
    if (!d) return -1;
    struct dirent *e;
    int found = 0;
    while ((e = readdir(d))) {
        if (!strcmp(e->d_name, name)) {
            found = 1;
            if (is_dir) *is_dir = (e->d_type == DT_DIR);
        }
    }
    closedir(d);
    return found;
}

int main(void) {
    int isd = 0;
    if (has("/", "hello.txt", &isd) != 1 || isd) return 1;
    if (has("/", "bin", &isd) != 1 || !isd) return 2;
    if (has("/", "nope", 0) != 0) return 3;
    struct stat st;
    if (stat("/hello.txt", &st) || !S_ISREG(st.st_mode) || st.st_size != 18) return 4;
    if (stat("/", &st) || !S_ISDIR(st.st_mode)) return 5;
    if (stat("/nope", &st) == 0) return 6;
    char cwd[64];
    if (!getcwd(cwd, sizeof cwd) || strcmp(cwd, "/")) return 7;
    if (chdir("/bin")) return 8;
    if (!getcwd(cwd, sizeof cwd) || strcmp(cwd, "/bin")) return 9;
    if (stat("tool.txt", &st) || st.st_size != 5) return 10;
    if (has(".", "tool.txt", 0) != 1) return 11;
    if (chdir("/hello.txt") == 0) return 12;
    if (chdir("..")) return 13;
    if (!getcwd(cwd, sizeof cwd) || strcmp(cwd, "/")) return 14;
    struct utsname u;
    if (uname(&u) || strcmp(u.machine, "x86_64")) return 15;
    struct timespec ts;
    if (clock_gettime(CLOCK_MONOTONIC, &ts)) return 16;
    if (access("/hello.txt", R_OK)) return 17;
    if (!access("/nope", F_OK)) return 18;
    printf("lsdir ok: sysname=%s\n", u.sysname);
    fflush(stdout);
    return 42;
}
