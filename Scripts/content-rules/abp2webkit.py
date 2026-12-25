#!/usr/bin/env python3
"""Adblock Plus filter lists (EasyList, EasyPrivacy) as WebKit content rule
lists — the browser's Shields (Scripts/fetch-content-rules.sh).

A deliberate subset, never a guess: network rules whose pattern and options
WebKit's content blockers can say exactly, generic element hiding
(`##selector`, as css-display-none), and their exceptions. Anything else —
site-specific hiding, scriptlets, $redirect, $csp, $removeparam, regex
filters, rules WebKit's regex can't express — is left out and counted.
Exceptions go after the blocks in every chunk: `ignore-previous-rules`
reaches only earlier rules of its own list. Each chunk stays far below
WebKit's 150,000 rules a list.

Usage: abp2webkit.py OUT_DIR LIST.txt...  → OUT_DIR/shields-N.json, stats on stderr.
"""
import json, os, re, sys

TYPES = {
    "script": "script", "image": "image", "stylesheet": "style-sheet", "font": "font", "media": "media",
    "xmlhttprequest": "raw", "websocket": "raw", "ping": "raw", "other": "raw", "subdocument": "document", "popup": "popup",
}
IGNORED_OPTIONS = {"match-case", "important", "1p", "first-party", "3p", "third-party", "~third-party", "all"}
CHUNK = 40000
SELECTORS_PER_RULE = 400


def regex_for(pattern):
    """An ABP pattern as WebKit's url-filter, or None when it can't be said."""
    if pattern.startswith("/") and pattern.endswith("/") and len(pattern) > 1:
        return None  # a regex filter: WebKit's dialect is narrower
    prefix = ""
    if pattern.startswith("||"):
        pattern = pattern[2:]
        prefix = r"^[^:]+:(//)?([^/]+\.)?"
    elif pattern.startswith("|"):
        pattern = pattern[1:]
        prefix = "^"
    suffix = ""
    if pattern.endswith("|"):
        pattern = pattern[:-1]
        suffix = "$"
    if not pattern or "|" in pattern:
        return None
    out = []
    for char in pattern:
        if char == "*":
            out.append(".*")
        elif char == "^":
            out.append("[/:?=&]")
        elif char.isascii() and (char.isalnum() or char in "-_%/:=&@~,!;'"):
            out.append(char)
        elif char.isascii() and char in ".+?$()[]{}\\":
            out.append("\\" + char)
        else:
            return None
    body = "".join(out)
    if body.startswith(".*"):
        body = body[2:]
    if not prefix and not body:
        return None
    # A pattern that ends on a separator: the end of the address counts too —
    # WebKit's addresses always carry a path, so the host's slash is there.
    return prefix + body + suffix


def domains(value):
    ifs, unless = [], []
    for name in value.split("|"):
        name = name.strip().lower()
        if not name or "*" in name or "/" in name:
            return None
        (unless if name.startswith("~") else ifs).append("*" + name.lstrip("~"))
    if ifs and unless:
        return None  # WebKit takes one or the other
    return ifs, unless


def network(line):
    exception = line.startswith("@@")
    if exception:
        line = line[2:]
    pattern, _, options = line.partition("$")
    if "$" in options:
        return None
    url = regex_for(pattern)
    if url is None:
        return None
    trigger = {"url-filter": url}
    types = []
    for option in filter(None, options.split(",")):
        name, _, value = option.partition("=")
        name = name.strip().lower()
        if name in ("third-party", "3p"):
            trigger["load-type"] = ["third-party"]
        elif name in ("~third-party", "1p", "first-party"):
            trigger["load-type"] = ["first-party"]
        elif name == "domain":
            parsed = domains(value)
            if parsed is None:
                return None
            ifs, unless = parsed
            if ifs:
                trigger["if-domain"] = ifs
            if unless:
                trigger["unless-domain"] = unless
        elif name == "match-case":
            trigger["url-filter-is-case-sensitive"] = True
        elif name in TYPES:
            types.append(TYPES[name])
        elif name in IGNORED_OPTIONS:
            continue
        else:
            return None  # ~types, $redirect, $csp, $removeparam, $document…
    if types:
        trigger["resource-type"] = sorted(set(types))
    action = {"type": "ignore-previous-rules" if exception else "block"}
    return exception, {"trigger": trigger, "action": action}


def convert(paths):
    blocks, exceptions, selectors = [], [], []
    skipped = 0
    for path in paths:
        with open(path, encoding="utf-8") as handle:
            for raw in handle:
                line = raw.strip()
                if not line or line.startswith(("!", "[")):
                    continue
                if "##" in line or "#@#" in line or "#?#" in line or "#$#" in line or "#%#" in line:
                    if line.startswith("##") and "#" not in line[2:].replace("\\#", "") or (
                        line.startswith("##") and not any(token in line for token in (":has(", ":-abp", ":xpath", ":style", ":matches"))
                    ):
                        selector = line[2:]
                        if selector and '"' not in selector and "\\" not in selector:
                            selectors.append(selector)
                            continue
                    skipped += 1
                    continue
                converted = network(line)
                if converted is None:
                    skipped += 1
                    continue
                exception, rule = converted
                (exceptions if exception else blocks).append(rule)
    hiding = [
        {"trigger": {"url-filter": ".*"}, "action": {"type": "css-display-none", "selector": ", ".join(selectors[i : i + SELECTORS_PER_RULE])}}
        for i in range(0, len(selectors), SELECTORS_PER_RULE)
    ]
    return blocks + hiding, exceptions, skipped, len(selectors)


def main():
    out, paths = sys.argv[1], sys.argv[2:]
    rules, exceptions, skipped, hidden = convert(paths)
    os.makedirs(out, exist_ok=True)
    for name in os.listdir(out):
        if name.startswith("shields-") and name.endswith(".json"):
            os.remove(os.path.join(out, name))
    room = CHUNK - len(exceptions)
    chunks = [rules[i : i + room] + exceptions for i in range(0, len(rules), room)]
    for index, chunk in enumerate(chunks, 1):
        with open(os.path.join(out, f"shields-{index}.json"), "w", encoding="utf-8") as handle:
            json.dump(chunk, handle, separators=(",", ":"), sort_keys=True)
    print(f"{len(rules)} rules ({hidden} hidden selectors), {len(exceptions)} exceptions, {skipped} left out, {len(chunks)} lists", file=sys.stderr)


if __name__ == "__main__":
    main()
