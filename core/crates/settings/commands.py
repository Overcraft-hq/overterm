"""Writes core/crates/settings/src/keybindings/commands.rs from Swift's
KeyCommands, as KeybindingsAnswerTests wrote them to
Tests/Answers/settings/commands.jsonl. A command added on main comes over by
running it again:

    python3 core/crates/settings/commands.py Tests/Answers/settings/commands.jsonl core/crates/settings/src/keybindings/commands.rs
    cargo fmt -p overterm-settings
"""
import json, sys
src, out = sys.argv[1], sys.argv[2]
def s(t):
    r = []
    for ch in t:
        if ch == '\\': r.append('\\\\')
        elif ch == '"': r.append('\\"')
        elif ord(ch) < 0x20: r.append('\\u{%x}' % ord(ch))
        else: r.append(ch)
    return '"' + ''.join(r) + '"'
def opt(v): return 'None' if v is None else 'Some(%s)' % s(v)
lines = ['//! Every command a key can do, in the order the Keyboard Shortcuts page lists', "//! them: the Swift app's `KeyCommands`, written by", '//! `core/crates/settings/commands.py` from what `Tests/Answers/settings/commands.jsonl`', "//! recorded; a command added on `main` comes here by running it again.", '', 'use super::Command;', '', '/// Every command.', 'pub static COMMANDS: &[Command] = &[']
for l in open(src):
    c = json.loads(l); a = c['answer']
    lines.append('    Command { id: %s, title: %s, group: %s, key: %s, ghostty: %s, menu: %s, editor: %s, browser: %s },' % (
        s(c['input']['id']), s(a['title']), s(a['group']), opt(a['key']), opt(a['ghostty']), str(a['menu']).lower(), str(a['editor']).lower(), str(a['browser']).lower()))
lines.append('];')
open(out, 'w').write('\n'.join(lines) + '\n')
