"""Writes core/crates/settings/src/schema/specs.rs from Swift's schema, as
SettingsSchemaAnswerTests wrote it to Tests/Answers/settings/schema.jsonl.

While both apps ship, a setting added on main reaches the Rust app this way:

    python3 core/crates/settings/specs.py Tests/Answers/settings/schema.jsonl core/crates/settings/src/schema/specs.rs
    cargo fmt -p overterm-settings
"""
import json, sys
# What this app says of a setting in its own words, where it does something else than Swift's.
HELP = {
    'notes.vaultPath': 'Empty: no vault. The Notes panel chooses one: a folder, one of the vaults Obsidian knows, or on a Mac “Overterm Notes” in iCloud Drive. An Obsidian vault\'s folder is used as it is.',
}
src, out = sys.argv[1], sys.argv[2]
def s(t):
    r = []
    for ch in t:
        if ch == '\\': r.append('\\\\')
        elif ch == '"': r.append('\\"')
        elif ch == '\n': r.append('\\n')
        elif ch == '\t': r.append('\\t')
        elif ch == '\r': r.append('\\r')
        elif ord(ch) < 0x20 or ch in '\u2028\u2029': r.append('\\u{%x}' % ord(ch))
        else: r.append(ch)
    return '"' + ''.join(r) + '"'
def opt(v): return 'None' if v is None else 'Some(%s)' % s(v)
def num(x):
    if isinstance(x, float):
        r = repr(x)
        return r if ('.' in r or 'e' in r) else r + '.0'
    return str(x) + '.0'
def choices(os):
    return '&[' + ', '.join('Choice { value: %s, label: %s, toggle: %s }' % (s(o['value']), s(o['label']), opt(o.get('toggle'))) for o in os) + ']'
def fields(fs, ind):
    parts = []
    for f in fs:
        parts.append('%sField { name: %s, kind: %s, help: %s, required: %s },' % (ind, s(f['name']), kind(f['kind'], ind + '    '), opt(f.get('help')), 'true' if f['required'] else 'false'))
    return '&[\n' + '\n'.join(parts) + '\n' + ind[:-4] + ']'
def kind(k, ind):
    t = k['type']
    if t == 'toggle': return 'Kind::Toggle'
    if t == 'color': return 'Kind::Color'
    if t == 'shortcut': return 'Kind::Shortcut'
    if t == 'choice': return 'Kind::Choice(%s)' % choices(k['options'])
    if t == 'order': return 'Kind::Order(%s)' % choices(k['options'])
    if t == 'dynamicChoice': return 'Kind::DynamicChoice(Source::%s)' % ('Themes' if k['source'] == 'themes' else 'MonospacedFonts')
    if t == 'integer': return 'Kind::Integer { min: %d, max: %d, step: %d, unit: %s }' % (k['min'], k['max'], k['step'], s(k['unit']))
    if t == 'number': return 'Kind::Number { min: %s, max: %s, step: %s }' % (num(k['min']), num(k['max']), num(k['step']))
    if t == 'text': return 'Kind::Text { placeholder: %s, monospaced: %s }' % (s(k['placeholder']), 'true' if k['monospaced'] else 'false')
    if t == 'file': return 'Kind::File(&[%s])' % ', '.join(s(x) for x in k['types'])
    if t == 'lines': return 'Kind::Lines { placeholder: %s }' % s(k['placeholder'])
    if t == 'list': return 'Kind::List { placeholder: %s }' % s(k['placeholder'])
    if t == 'entries': return 'Kind::Entries { noun: %s, fields: %s }' % (s(k['noun']), fields(k['fields'], ind + '    '))
    if t == 'records': return 'Kind::Records(%s)' % fields(k['fields'], ind + '    ')
    raise SystemExit('unknown kind ' + t)
lines = ['//! Every setting, in the order the Settings page shows them: the same keys,', '//! sections, kinds, defaults and security marks as the Swift app\'s', '//! `SettingsSchema`, which `Tests/Answers/settings/schema.jsonl` holds them to.', '//! Written by `core/crates/settings/specs.py` from Swift\'s; a setting added on', '//! `main` comes here by running it again. What this app says in words of its', '//! own is in that script.', '', 'use super::{Choice, Field, Kind, Section, Source, Spec};', '', '/// Every setting.', 'pub static SPECS: &[Spec] = &[']
for l in open(src):
    c = json.loads(l); a = c['answer']; key = c['input']['key']
    hc = a.get('helpCommand')
    al = a.get('allowedItems')
    lines.append('    Spec {')
    lines.append('        key: %s,' % s(key))
    lines.append('        section: Section::%s,' % (a['section'][0].upper() + a['section'][1:]))
    lines.append('        group: %s,' % s(a['group']))
    lines.append('        title: %s,' % s(a['title']))
    lines.append('        help: %s,' % opt(HELP.get(key, a.get('help'))))
    lines.append('        kind: %s,' % kind(a['kind'], '            '))
    lines.append('        default: %s,' % opt(a['default']))
    lines.append('        ghostty: %s,' % opt(a.get('ghostty')))
    lines.append('        requires: %s,' % opt(a.get('requires')))
    lines.append('        held: %s,' % ('true' if a['held'] else 'false'))
    lines.append('        help_command: %s,' % ('None' if hc is None else 'Some((%s, %s))' % (s(hc['title']), s(hc['id']))))
    lines.append('        allowed_items: %s,' % ('None' if al is None else 'Some(&[%s])' % ', '.join(s(x) for x in al)))
    lines.append('    },')
lines.append('];')
open(out, 'w').write('\n'.join(lines) + '\n')
