"""Records what real programs write to a terminal of 80 by 24, in an empty home:

    record.py <folder with x/xterm-ghostty> <where to>

The recordings are checked in; this is how they were made. Everything in them
is made up here, and the one name of the machine's there is, the user's in top,
is replaced by another of its length.
"""

import fcntl, getpass, os, pty, select, struct, subprocess, sys, tempfile, termios, time

terminfo, target = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
home = tempfile.mkdtemp()
environment = {
    "HOME": home, "PATH": "/usr/bin:/bin", "TERM": "xterm-ghostty", "TERMINFO": terminfo,
    "COLORTERM": "truecolor", "LANG": "C.UTF-8", "TZ": "UTC", "GIT_CONFIG_NOSYSTEM": "1",
    "GIT_AUTHOR_NAME": "Someone", "GIT_AUTHOR_EMAIL": "someone@example.com",
    "GIT_COMMITTER_NAME": "Someone", "GIT_COMMITTER_EMAIL": "someone@example.com",
}


def record(name, command, keys, folder=home):
    """Keys are typed one after another, each once what came before is drawn."""
    child, terminal = pty.fork()
    if child == 0:
        time.sleep(0.2)
        os.chdir(folder)
        os.execvpe(command[0], command, environment)
    fcntl.ioctl(terminal, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 800, 480))
    output = b""

    def drain(quiet):
        nonlocal output
        while select.select([terminal], [], [], quiet)[0]:
            try:
                more = os.read(terminal, 65536)
            except OSError:
                return
            if not more:
                return
            output += more

    drain(0.6)
    for key in keys:
        os.write(terminal, key.encode())
        drain(0.4)
    os.close(terminal)
    os.waitpid(child, 0)
    user = getpass.getuser()[:8].encode()
    output = output.replace(user, b"somebody"[: len(user)].ljust(len(user), b"y"))
    with open(os.path.join(target, name + ".rec"), "wb") as file:
        file.write(output)
    print(name, len(output))


source = '''//! A counter, with a word or two: türkçe, 日本語.
use std::collections::HashMap;

/// Counts the words of a text.
pub fn count(text: &str) -> HashMap<String, usize> {
    let mut words = HashMap::new();
    for word in text.split_whitespace() {
        *words.entry(word.to_lowercase()).or_insert(0) += 1;
    }
    words // a line long enough to go over the right side of the screen: ''' + "again and " * 9 + '''
}

#[test]
fn one_two_two() {
    let words = count("one two\\tTwo");
    assert_eq!(words["two"], 2);
}
''' + "".join(f"\nconst LINE_{n}: u32 = {n * 7919};\n" for n in range(40))
with open(os.path.join(home, "count.rs"), "w") as file:
    file.write(source)

# Syntax colours, splits, a search, folding, inserting and undoing; left open,
# on the alternate screen.
record("vim", ["vim", "-u", "NONE", "-N", "-i", "NONE", "-n", "count.rs"], [
    ":syntax on\r", ":set number hlsearch laststatus=2 cursorline\r", "/words\r", "nn", "\x04", "\x15",
    ":vsplit\r", "10j", "oinserted: 日本 e\u0301\x1b", "u", ":split\r", "G", "\x02", "\x19\x19", ":set list\r",
])

# Forward, back over the top (reverse index), a search, a line's number, and out.
record("less", ["less", "-R", "-N", "count.rs"], [" ", "j", "j", "k", "b", "/LINE_1\r", "n", "G", "kkkk", "g"])

# Only its own process and the recorder's.
record("top", ["top", "-d", "9", "-p", f"{os.getpid()},1"], ["", "", "c", "1", "z", "x", "", "q"])

repository = os.path.join(home, "repository")
run = lambda *words, when=0: subprocess.run(
    ["git", *words], cwd=repository, check=True, capture_output=True,
    env={**environment, "GIT_AUTHOR_DATE": f"{1700000000 + when} +0000", "GIT_COMMITTER_DATE": f"{1700000000 + when} +0000"})
os.mkdir(repository)
run("init", "-q", "-b", "main")
for n in range(12):
    run("commit", "-q", "--allow-empty", "-m", f"area: change {n}, with a subject that is long enough to be wrapped or cut at the side", when=n * 100)
    if n in (3, 6):
        run("branch", f"topic-{n}")
    if n in (5, 9):
        topic = f"topic-{3 if n == 5 else 6}"
        run("checkout", "-q", topic)
        run("commit", "-q", "--allow-empty", "-m", f"{topic}: düzeltme 修正", when=n * 100 + 10)
        run("checkout", "-q", "main")
        run("merge", "-q", "--no-ff", "-m", f"Merge {topic}", topic, when=n * 100 + 20)
record("git", ["git", "-c", "core.pager=cat", "log", "--graph", "--color=always", "--decorate", "--stat"], [], repository)
record("git-pager", ["git", "-c", "core.pager=less -R -S", "log", "--graph", "--oneline", "--all", "--color=always"], ["jj", "\x1b[C", "\x1b[D"], repository)

# An agent's screen: a box to type in at the bottom that is drawn again and
# again over what it was, in one piece (mode 2026), while lines go up above it.
agent = r'''
import sys, time
out = sys.stdout
def box(text, spin):
    line = "─" * 78
    return (f"\x1b[38;2;215;119;87m{spin}\x1b[39m \x1b[2mThinking… (esc to interrupt)\x1b[22m\r\n"
            f"\x1b[38;5;244m╭{line}╮\x1b[39m\r\n\x1b[38;5;244m│\x1b[39m > {text}\x1b[7m \x1b[27m"
            f"{' ' * (74 - len(text))}\x1b[38;5;244m│\x1b[39m\r\n\x1b[38;5;244m╰{line}╯\x1b[39m\r\n"
            f"  \x1b[2m? for shortcuts\x1b[22m")
out.write("\x1b[?25l\x1b[?2004h\x1b[?1004h" + box("", "✻"))
typed = "count the words"
for step in range(40):
    out.write("\x1b[?2026h\r\x1b[4A\x1b[J" if step % 3 else "\x1b[?2026h" + "\x1b[2K\x1b[1A" * 4 + "\x1b[2K\x1b[G")
    if step % 4 == 0:
        out.write(f"\x1b[1m⏺\x1b[22m \x1b]8;;https://example.com/{step}\x1b\\Read(count.rs)\x1b]8;;\x1b\\ line {step}\r\n"
                  f"  ⎿  \x1b[48;2;4;47;46m\x1b[38;2;80;200;80m+ {step} a line that was added, long enough to be wrapped by the terminal\x1b[K\x1b[m\r\n"
                  f"     \x1b[48;2;61;1;0m\x1b[9m- {step} and one that is gone\x1b[29m\x1b[K\x1b[0m\r\n\r\n")
    out.write(box(typed[:step // 2], "·✢✳✶✻✽"[step % 6]) + "\x1b[?2026l")
    out.flush()
'''
record("agent", ["python3", "-c", agent], [])

# Letters that take two columns or none, at the side too, and written over.
wide = r'''
import sys
w = sys.stdout.write
w("日本語 한국어 中文 ｆｕｌｌ ﾊﾝｶｸ\r\n")
w("e\u0301 a\u0308\u0323 g\u0308 \u0e01\u0e33 \u0915\u094d\u0937\u093f \u0646\u064e\u0635\u0651 ş̈\r\n")
w("👩‍💻 👨‍👩‍👧‍👦 👍🏽 🇹🇷🇯🇵 ❤️ ❤ ☎️ 1️⃣ 🏴󠁧󠁢󠁥󠁮󠁧󠁿 ©️\r\n")
w("x" * 79 + "日\r\n" + "y" * 78 + "日z\r\n" + "z" * 79 + "👩‍💻\r\n")
w("日本語日本語\x1b[6D|\x1b[3D|\r\n")
w("👍\x1b[D!\r\n日本\r\x1b[P\r\nab日本cd\x1b[5D\x1b[2@\r\n日本日本\x1b[6D\x1b[X\r\n")
w("\x1b[4munder 日 line\x1b[m \x1b[4:3m\x1b[58;2;255;0;0mcurly\x1b[m \x1b[21mdouble\x1b[m \x1b[4:4mdotted\x1b[m \x1b[4:5mdashed\x1b[m \x1b[53mover\x1b[m \x1b[5mblink\x1b[m \x1b[8mhidden\x1b[m\r\n")
w("\x1b[7m inverse 日 \x1b[31;42mred on green\x1b[m \x1b[1;3;2;9mall four\x1b[m \x1b[38;5;208m208\x1b[48;5;25m on 25\x1b[m\r\n")
w("a\tb\t日\tc\r\n\x1b(0lqqk\x1b(B \u200bzero\u200d width\u2060 \u00adsoft\r\n")
w("A\x1b[80Gend\x1b[1;1H")
w("\x1b[20;1H\x1b[J" + "wrapped 日本語 " * 9)
'''
record("wide", ["python3", "-c", wide], [])

# What programs ask a terminal, colours set and taken back among it. Not its
# size in pixels: that is the font's.
asks = r'''
import sys
w = sys.stdout.write
w("\x1b[c\x1b[>c\x1b[=c\x1b[>q\x1b[5n\x1b[?996n\x1b[21t\x05")
w("\x1b]4;1;?\x07\x1b]10;?\x1b\\\x1b]12;?\x07\x1b]4;1;#102030;200;?\x07\x1b]4;1;?\x07\x1b]104;1\x07\x1b]4;1;?\x07")
w("\x1b]11;#010203\x07\x1b]11;?\x07\x1b]12;red\x07\x1b]12;?\x07\x1b]21;foreground=?;cursor=?\x1b\\")
w("\x1bP+q544e;524742;436f;6b63757531;6e6f\x1b\\\x1bP$q\"p\x1b\\\x1bP$qs\x1b\\\x1bP$qx\x1b\\")
w("\x1b[>5u\x1b[?u\x1b[=2;2u\x1b[?u\x1b[<u\x1b[?u\x1b[>4;2m\x1b[?4m")
w("\x1b[2;5r\x1b[?6h\x1b[6n\x1b[?6l\x1b[r\x1b[?69h\x1b[3;9s\x1bP$qs\x1b\\\x1b[?69l")
w("\x1b[1;4;38;5;9;48;2;1;2;3mstyled\x1bP$qm\x1b\\\x1b[m\x1b[1$}")
w("\x1b[?1049h\x1b[?1049$p\x1b[?1049l\x1b_Gi=7,a=q,s=1,v=1,f=24;AAAA\x1b\\\x1b_Gi=8,a=q,t=f,s=1,v=1;L2V0Yy9ub3doZXJl\x1b\\")
'''
record("asks", ["python3", "-c", asks], [])
