#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

int main(void) {
    int ends[2], counter = 0;
    char *memory = malloc(8 * 1024 * 1024);
    if (!memory || pipe(ends)) return 1;
    memset(memory, 17, 8 * 1024 * 1024);
    int child = fork();
    if (child < 0) return 1;
    close(ends[child ? 0 : 1]);
    FILE *log = fopen(child ? "parent" : "child", "a");
    if (!log) return 1;
    for (;;) {
        if (child) {
            ++counter;
            if (write(ends[1], &counter, sizeof counter) != sizeof counter) return 1;
        } else if (read(ends[0], &counter, sizeof counter) != sizeof counter) return 1;
        fprintf(log, "%d %d %d\n", getpid(), counter, memory[counter % 8192]);
        fflush(log);
        usleep(50000);
    }
}
