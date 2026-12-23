// Disposable, headless stand-in for the first timer tick of a launched bar.
#include <string.h>
#include <signal.h>
#include <sys/file.h>
#include <unistd.h>
int main(int argc, char **argv) {
    if (argc != 3 || strcmp(argv[1], "--relaunch") ||
        (strcmp(argv[2], "--updated") && strcmp(argv[2], "--restored"))) return 1;
    if (flock(STDIN_FILENO, LOCK_EX | LOCK_NB) != 0) return 2;
#ifdef EXIT_BEFORE_READY
    return 3;
#elif defined(STALL_BEFORE_READY)
    if (write(STDOUT_FILENO, "TenBar ", 7) != 7) return 4;
    for (;;) pause();
#else
    const char ready[] = "TenBar " TENBAR_VERSION " ready\n";
    if (write(STDOUT_FILENO, ready, sizeof(ready)-1) != sizeof(ready)-1) return 4;
#if defined(EXIT_AFTER_READY)
    usleep(150000);
    return EXIT_AFTER_READY;
#elif defined(SIGNAL_AFTER_READY)
    usleep(150000);
    raise(SIGKILL);
    return 5;
#else
    // A real TenBar stays alive. For tests, exit on the watchdog's disconnect.
    char c;
    read(STDOUT_FILENO, &c, 1);
    return 0;
#endif
#endif
}
