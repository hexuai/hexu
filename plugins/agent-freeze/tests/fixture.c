#define _GNU_SOURCE
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

struct channel {
    FILE *send, *reply;
};

static struct channel spawn(int index, int leaf);

static void tick(int index, struct channel *children, int count) {
    char name[32];
    snprintf(name, sizeof name, "tick%d", index);
    FILE *log = fopen(name, "a");
    char *memory = malloc(8 * 1024 * 1024);
    if (!log || !memory) exit(1);
    memset(memory, 17, 8 * 1024 * 1024);
    for (int n = 1;; n++) {
        int received;
        if (index && (scanf("%d", &received) != 1 || received != n)) exit(1);
        for (int i = 0; i < count; i++) {
            fprintf(children[i].send, "%d\n", n);
            fflush(children[i].send);
            if (fscanf(children[i].reply, "%d", &received) != 1 || received != n) exit(1);
        }
        fprintf(log, "%d %d %d\n", getpid(), n, memory[n % 8192]);
        fflush(log);
        if (index) {
            printf("%d\n", n);
            fflush(stdout);
        } else {
            usleep(100000);
        }
    }
}

static struct channel spawn(int index, int leaf) {
    int down[2], up[2];
    if (pipe(down) || pipe(up)) exit(1);
    int pid = fork();
    if (pid < 0) exit(1);
    if (!pid) {
        if (dup2(down[0], 0) < 0 || dup2(up[1], 1) < 0 || close_range(3, ~0U, 0)) exit(1);
        if (leaf) {
            char name[32];
            snprintf(name, sizeof name, "tick%d", index);
            execl("/bin/sh", "sh", "-c",
                  "exec 3>>\"$1\"; n=0; while read -r v; do n=$((n+1)); "
                  "[ \"$v\" = \"$n\" ] || exit 1; echo \"$$ $n 17\" >&3; echo \"$n\"; done",
                  "leaf", name, (char *)NULL);
            exit(1);
        }
        struct channel child = spawn(index + 3, 1);
        tick(index, &child, 1);
    }
    close(down[0]);
    close(up[1]);
    struct channel pair = {fdopen(down[1], "w"), fdopen(up[0], "r")};
    if (!pair.send || !pair.reply) exit(1);
    return pair;
}

int main(void) {
    struct channel workers[3];
    for (int i = 0; i < 3; i++) workers[i] = spawn(i + 1, 0);
    tick(0, workers, 3);
}
