/* What macOS loads into an unchanged NetHack that ascend starts. There no program may look into another without rights of its own, so the
   game copies itself: at its wait for a key it does what it is asked to by way of a socket. It is asked nothing at any other time, and
   nothing here looks at the game.

   Its answers are one kind: how many keys it has taken, each time it waits for the next. */
#include <copyfile.h>
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <malloc/malloc.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/clonefile.h>
#include <sys/event.h>
#include <sys/select.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <unistd.h>

/* The same as in `mac.rs`: what is asked, how many bytes follow, and with some of them two files. */
struct ask { uint32_t what, len; };
enum { KEYS = 'k', COPY = 'c', BECOME = 'b', LEAVE = 'l' };
struct told { int32_t pid; uint32_t taken; };

/* Where it is asked, and where the first to ask knocks. */
static int line = -1, door = -1;
static int copy;
/* The terminal of the game that its player started, which every copy keeps for the one that wins. After `su` it opens for nobody anew. */
static int terminal[3] = {-1, -1, -1};
static pid_t group;
static char keys[4096];
static size_t next, have;
/* How many bytes of the last keys it was sent are still on their way. */
static uint32_t coming;
static uint32_t taken;
static int waits;

static void answers_to(int fd) {
    int yes = 1;
    line = fd;
    fcntl(fd, F_SETFD, FD_CLOEXEC);
    setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &yes, sizeof yes);
    taken = 0;
    waits = 0;
}

/* A copy ends as soon as nobody holds the other end of its line, whatever it is at. So nobody has to kill it by its number, which may be
   another's by then. */
static void heard(int signal) {
    char none;
    (void)signal;
    if (copy && recv(line, &none, 1, MSG_PEEK | MSG_DONTWAIT) == 0)
        _exit(0);
}

/* What the game does when its terminal is closed. Told of it twice it would break what it saves, and macOS may tell it too. */
static struct sigaction hangs_up;
static volatile sig_atomic_t hung_up;
static void hangs_up_once(int signal) {
    if (!hung_up++ && hangs_up.sa_handler != SIG_DFL && hangs_up.sa_handler != SIG_IGN)
        hangs_up.sa_handler(signal);
}

/* Who started the game, how it is to end where that one is killed, and what tells of it. The shell has the terminal then. */
static int starter, ends_by, ended = -1;
static void watches_starter(void) {
    struct kevent of;
    if (!starter)
        return;
    ended = kqueue();
    fcntl(ended, F_SETFD, FD_CLOEXEC);
    EV_SET(&of, starter, EVFILT_PROC, EV_ADD, NOTE_EXIT, 0, 0);
    if (kevent(ended, &of, 1, 0, 0, 0) < 0)
        raise(ends_by);
}

/* What the game itself starts, such as what unpacks its save, is to be without this. Its wrapper hands it on. */
__attribute__((constructor)) static void keeps_apart(void) {
    if (dlsym(RTLD_MAIN_ONLY, "gf"))
        unsetenv("DYLD_INSERT_LIBRARIES");
}

static void open_door(void) {
    struct sockaddr_un at = {.sun_family = AF_UNIX};
    const char *games = getenv("ASCEND_GAMES");
    if (!games || snprintf(at.sun_path, sizeof at.sun_path, "%s/%d", games, getpid()) >= (int)sizeof at.sun_path)
        return;
    unlink(at.sun_path);
    door = socket(AF_UNIX, SOCK_STREAM, 0);
    fcntl(door, F_SETFD, FD_CLOEXEC);
    if (bind(door, (struct sockaddr *)&at, sizeof at) || listen(door, 1)) {
        close(door);
        door = -1;
    }
}

/* Reads `n` bytes of a request, and the files that come with its first. */
static int hears(void *to, size_t n, int files[2]) {
    char *at = to;
    while (n) {
        union { struct cmsghdr head; char room[CMSG_SPACE(2 * sizeof(int))]; } with;
        struct iovec part = {at, n};
        struct msghdr m = {.msg_iov = &part, .msg_iovlen = 1};
        if (files)
            m.msg_control = &with, m.msg_controllen = sizeof with;
        ssize_t got = recvmsg(line, &m, 0);
        if (got <= 0)
            return 0;
        if (files && m.msg_controllen >= CMSG_LEN(2 * sizeof(int)))
            memcpy(files, CMSG_DATA(&with.head), 2 * sizeof(int));
        files = 0;
        at += got;
        n -= got;
    }
    return 1;
}

/* Goes from the folder `from` to `to`, with files of its own in place of those that it shares with the game it is a copy of: they would
   share how far each has read, too. */
static int moves(const char *from, const char *to) {
    size_t n = strlen(from);
    for (int fd = 3; fd < 64; fd++) {
        struct stat is;
        char was[PATH_MAX], now[PATH_MAX];
        if (fd == line || fstat(fd, &is) || !S_ISREG(is.st_mode) || !is.st_nlink || fcntl(fd, F_GETPATH, was))
            continue;
        int inside = !strncmp(was, from, n) && was[n] == '/';
        snprintf(now, sizeof now, "%s%s", inside ? to : "", inside ? was + n : was);
        int own = open(now, fcntl(fd, F_GETFL) & (O_ACCMODE | O_APPEND));
        if (own < 0)
            return 0;
        lseek(own, lseek(fd, 0, SEEK_CUR), SEEK_SET);
        int ends = fcntl(fd, F_GETFD);
        dup2(own, fd);
        fcntl(fd, F_SETFD, ends);
        close(own);
    }
    return !chdir(to);
}

/* A NetHack built with VAR_PLAYGROUND puts the folder it writes in before a file's name: where it has that, what it is, and where the game
   itself stands. A copy is to write where it stands. */
static char *writes, wrote[PATH_MAX], stands[PATH_MAX];
static void writes_here(const char *folder) {
    size_t n = strlen(folder);
    char **at = dlsym(RTLD_MAIN_ONLY, "gf"), **end = dlsym(RTLD_MAIN_ONLY, "gg");
    for (; !writes && at && at < end; at++)
        if (malloc_size(*at) >= n + 2 && !strncmp(*at, folder, n) && !strcmp(*at + n, "/"))
            writes = *at;
    if (!writes)
        return;
    getcwd(stands, sizeof stands);
    strcpy(wrote, writes);
    strcpy(writes, "./");
}

/* Becomes a copy that plays in the folder `to`, made here of `from`, and is asked and draws by way of `with`. */
static void begins(const char *from, const char *to, const int with[2]) {
    if (!copy)
        writes_here(from);
    copy = 1;
    /* What tells of its starter is not copied. */
    ended = -1;
    /* A key typed at the terminal is none of its business. */
    setpgid(0, 0);
    close(line);
    if (door >= 0)
        close(door);
    door = -1;
    for (int fd = 0; fd < 3 && terminal[fd] < 0; fd++)
        terminal[fd] = fcntl(fd, F_DUPFD_CLOEXEC, 3);
    int none = open("/dev/null", O_RDONLY);
    dup2(none, 0);
    dup2(with[1], 1);
    dup2(with[1], 2);
    close(none);
    close(with[1]);
    answers_to(with[0]);
    struct sigaction hears = {.sa_handler = heard, .sa_flags = SA_RESTART};
    sigaction(SIGIO, &hears, 0);
    fcntl(line, F_SETOWN, getpid());
    fcntl(line, F_SETFL, fcntl(line, F_GETFL) | O_ASYNC);
    heard(SIGIO);
    /* The folder of the first copy was laid out for it. */
    int made = !strcmp(from, to) || !access(to, F_OK) || !clonefile(from, to, 0)
        || !copyfile(from, to, 0, COPYFILE_ALL | COPYFILE_RECURSIVE);
    if (!made || !moves(from, to))
        _exit(1);
}

/* Has a copy of itself made. It is no child of the game that its player started, which would come upon its end some day. */
static void copies(const char *from, const char *to, const int with[2]) {
    pid_t between = copy ? 0 : fork();
    if (between) {
        /* None where no more processes may be made: the game must stand all the same. */
        if (between > 0)
            waitpid(between, 0, 0);
        return;
    }
    pid_t made = fork();
    if (!made)
        begins(from, to, with);
    else if (!copy)
        _exit(0);
}

/* Does the next thing it is asked. */
static void serves(void) {
    struct ask ask;
    int with[2] = {-1, -1};
    static char words[2 * PATH_MAX];
    if (coming) {
        ssize_t got = read(line, keys, coming < sizeof keys ? coming : sizeof keys);
        if (got > 0) {
            next = 0;
            have = got;
            coming -= got;
            return;
        }
    }
    if (coming || !hears(&ask, sizeof ask, with)) {
        /* Nobody asks any more. */
        if (copy)
            _exit(0);
        close(line);
        line = -1;
        coming = 0;
        return;
    }
    if (ask.what == KEYS) {
        coming = ask.len;
        waits = 0;
        return;
    }
    /* Copies of it that have ended. */
    while (copy && waitpid(-1, 0, WNOHANG) > 0) {}
    if (ask.len >= sizeof words || !hears(words, ask.len, 0))
        return;
    words[ask.len] = 0;
    const char *to = words + strlen(words) + 1;
    if (ask.what == BECOME || ask.what == LEAVE) {
        /* Its file is here, and ascend may let go of it. */
        struct told told = {getpid(), taken};
        write(line, &told, sizeof told);
    }
    if (ask.what == COPY) {
        copies(words, to, with);
        if (line == with[0])
            return;
    } else if (ask.what == BECOME) {
        /* The game that was won goes on in the terminal of the one it is a copy of, in its folder and among its jobs. */
        for (int fd = 0; fd < 3; fd++)
            dup2(terminal[fd], fd);
        setpgid(0, group);
        moves(words, to);
        if (writes) {
            strcpy(writes, wrote);
            chdir(stands);
        }
        copy = 0;
        signal(SIGIO, SIG_DFL);
        watches_starter();
        close(with[0]);
        /* The other is open as long as it plays. */
        fcntl(with[1], F_SETFD, FD_CLOEXEC);
        /* Out of turn it could not set the terminal, and would leave it as no shell wants it. */
        for (pid_t front; (front = tcgetpgrp(0)) > 0 && front != group;)
            usleep(1000);
        return;
    } else if (ask.what == LEAVE) {
        /* That one waits for its end, and ends then. */
        char none;
        signal(SIGINT, SIG_IGN);
        signal(SIGQUIT, SIG_IGN);
        signal(SIGHUP, SIG_IGN);
        close(with[1]);
        while (read(with[0], &none, 1) < 0) {}
        _exit(0);
    }
    close(with[0]);
    close(with[1]);
}

/* What the game calls for getchar. */
static int key(void) {
    static int begun;
    if (!begun) {
        begun = 1;
        group = getpgrp();
        struct sigaction once = {.sa_handler = hangs_up_once, .sa_flags = SA_RESTART};
        sigaction(SIGHUP, &once, &hangs_up);
        const char *ends = getenv("ASCEND_ENDS");
        if (ends)
            sscanf(ends, "%d %d", &starter, &ends_by);
        watches_starter();
        open_door();
    }
    while (next == have) {
        if (line >= 0) {
            struct told told = {getpid(), taken};
            if (!waits && !coming) {
                write(line, &told, sizeof told);
                waits = 1;
            }
            serves();
            continue;
        }
        /* Its player is gone, and it ends once it has no more to read. */
        if (hung_up)
            return EOF;
        fd_set from;
        FD_ZERO(&from);
        FD_SET(0, &from);
        if (door >= 0)
            FD_SET(door, &from);
        if (ended >= 0)
            FD_SET(ended, &from);
        if (select(FD_SETSIZE, &from, 0, 0, 0) < 0)
            continue;
        if (ended >= 0 && FD_ISSET(ended, &from)) {
            close(ended);
            ended = -1;
            raise(ends_by);
            continue;
        }
        if (door >= 0 && FD_ISSET(door, &from)) {
            answers_to(accept(door, 0, 0));
            continue;
        }
        ssize_t got = read(0, keys, sizeof keys);
        /* One that was stopped for reading out of turn reads again. */
        if (got < 0 && errno == EINTR)
            continue;
        if (got <= 0) {
            /* Its terminal is closed. One that was not in front there was not told, and would ask for ever. */
            raise(SIGHUP);
            return EOF;
        }
        next = 0;
        have = got;
    }
    taken++;
    return (unsigned char)keys[next++];
}

__attribute__((used, section("__DATA,__interpose"))) static struct {
    const void *with, *of;
} getchars = {key, getchar};
