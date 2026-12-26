#!/usr/bin/env python3
# Whether the window's strings keep to docs/ui-words.md, without building
# anything:
#
#     scripts/ui-words-check.py                     strings new or changed since origin/master
#     scripts/ui-words-check.py --base <ref>        ... since another ref
#     scripts/ui-words-check.py --all               every string
#     scripts/ui-words-check.py --self-test         each check on small cases
#
# The strings are the ones the source marks for translation (`@tr` in
# the Slint files, `tr!` in greycard-ui), read by translations-check.py's
# readers, on both sides: the working tree's files, and the base ref's
# through `git cat-file`. We read the source and not
# translations/greycard.pot because a pull request leaves the catalogs
# alone and the maintainer refreshes them at the merge, so the working
# tree's .pot is behind the source on every pull request that adds
# words. A string is new when its context, English, and plural are not
# all in the base.
#
# Two tiers. An error is a check with no false hit on the whole catalog:
# it fails. A warning is a heuristic: it prints, and under GitHub Actions
# it becomes an annotation on the pull request, but never fails.
# scripts/ui-words-allow.txt excuses one string from one check, with a
# reason.
#
# Exits 1 on an error, 2 when the base ref cannot be read, 0 otherwise.
# Python 3.9 or later, no packages.
import argparse
import importlib.util
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ALLOW = "scripts/ui-words-allow.txt"
SOURCE_DIRS = ("crates/greycard-slint/ui", "crates/greycard-ui/src")

_spec = importlib.util.spec_from_file_location(
    "translations_check", os.path.join(ROOT, "scripts", "translations-check.py"))
TC = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(TC)


# ---------------------------------------------------------------- strings


class S:
    """One marked string: where it is, and what a translator is told."""

    def __init__(self, ctx, msgid, plural, where, comments=()):
        self.ctx, self.msgid, self.plural = ctx, msgid, plural
        self.where, self.comments = where, list(comments)

    def key(self):
        return (self.ctx, self.msgid, self.plural)

    def texts(self):
        yield self.msgid
        if self.plural:
            yield self.plural


def comments_above(lines, line):
    """The `//` lines right above line `line` (1-based), as the
    extractors hand them to translators."""
    out = []
    i = line - 2
    while i >= 0 and lines[i].strip().startswith("//"):
        out.insert(0, lines[i].strip()[2:].strip())
        i -= 1
    return out


def marks_of(files):
    """`files` is [(path relative to ROOT, text)]; the strings they mark,
    one a key, at the first place each is marked."""
    sources, text_of = [], {}
    for path, text in files:
        kind = "slint" if path.endswith(".slint") else "rust"
        lex = TC.lex_slint if kind == "slint" else TC.lex_rust
        sources.append((os.path.join(ROOT, path), kind, lex(text)))
        text_of[path] = text.split("\n")
    out = {}
    for m in TC.source_marks(sources):
        path, _, line = m.where.rpartition(":")
        s = S(m.ctx, m.msgid, m.plural, m.where,
              comments_above(text_of.get(path, []), int(line)))
        prior = out.get(s.key())
        if prior is None:
            out[s.key()] = s
        elif s.comments and not prior.comments:
            prior.comments = s.comments
    return out


def tree_files():
    files = []
    for d in SOURCE_DIRS:
        for top, _, names in os.walk(os.path.join(ROOT, d)):
            for n in names:
                if n.endswith((".slint", ".rs")):
                    p = os.path.join(top, n)
                    with open(p, encoding="utf-8") as f:
                        files.append((TC.rel(p), f.read()))
    return sorted(files)


def git(*args, data=None):
    return subprocess.run(["git", "-C", ROOT, *args], input=data,
                          capture_output=True, check=False)


def ref_files(ref):
    """The source files at `ref`, through one `git cat-file --batch`."""
    ls = git("ls-tree", "-r", "-z", "--format=%(objectname) %(path)", ref,
             "--", *SOURCE_DIRS)
    if ls.returncode:
        # Older git has no --format: the default form is
        # "<mode> <type> <object>\t<path>".
        ls = git("ls-tree", "-r", "-z", ref, "--", *SOURCE_DIRS)
        if ls.returncode:
            return None
        pairs = []
        for rec in ls.stdout.decode().split("\0"):
            if rec:
                meta, path = rec.split("\t", 1)
                pairs.append((meta.split()[2], path))
    else:
        pairs = [tuple(r.split(" ", 1)) for r in ls.stdout.decode().split("\0") if r]
    pairs = [(o, p) for o, p in pairs if p.endswith((".slint", ".rs"))]
    out = git("cat-file", "--batch",
              data="".join(o + "\n" for o, _ in pairs).encode())
    if out.returncode:
        return None
    buf, i, files = out.stdout, 0, []
    for _, path in pairs:
        nl = buf.index(b"\n", i)
        size = int(buf[i:nl].split()[2])
        files.append((path, buf[nl + 1:nl + 1 + size].decode("utf-8")))
        i = nl + 1 + size + 1
    return files


# ---------------------------------------------------------------- checks

PH = re.compile(r"(?<!\{)\{[a-z_0-9]*\}(?!\})")


def bare(t):
    """The text with its placeholders taken out."""
    return PH.sub("", t)


# Words a sentence may capitalize mid-way: the places, tools, tabs,
# sliders, models, and menus the app names, keys, and brands.
NAMES = set("""
Library Develop Grid Loupe Compare Cull Lightbox Settings Fit Fill Done
Patch Subject People Sky Object Depth Whole Linear Radial Temperature Tint
Exposure Dehaze Chroma Lens Models Film Folders Add Copy Paste Sync Delete Replace
With Back Remove Move Clear Download Edit Effects Info Masks Crop Retouch
Proof Keys Output Export Import Offline
Lightroom RawTherapee PureRAW Windows Mac macOS Linux Ctrl Shift Alt Esc
Option Enter Tab Space Home End Runtime License Licenses Kept Bus Province
Name Set Not Unsure Removed Refitting Nothing The PNG JPEG TIFF
""".split())

# One-word strings that read as a noun or a verb.
AMBIGUOUS = set("""
Reset Sync Import Move Fill Clone Heal Patch Grain Pick Reject Restore Rename
Crop Look Focus Export Copy Paste Stack Flag Label Rating Set Fit Merge
Erase Invert Unstack Unflag Delete Clear Apply Dismiss Close Original Light
Film Negative Slide Point Profile Preset Style Mask Shape Lens Scale Border
""".split())

# The words we do not use, and the one we do (docs/ui-words.md).
BANNED = [
    (r"\bphotos?\b", "frame (or picture, for its pixels)"),
    (r"\bimages?\b", "frame (or picture, for its pixels)"),
    (r"\bdirector(y|ies)\b", "folder"),
    (r"\bvirtual cop(y|ies)\b", "version"),
    (r"\b(un)?tag(s|ged)?\b", "keyword"),
    (r"\bpanes?\b", "panel"),
    (r"\bsidebars?\b", "panel"),
    (r"\bsheets?\b", "menu, or name the thing"),
    (r"\bdialog(ue)?s?\b", "menu, or name the thing"),
    (r"\bthe log has\b", "see the log"),
]

# Words and phrases we usually say otherwise; a person decides.
DISCOURAGED = [
    (r"\{[a-z_]*\} (more )?pictures?\b|\bno pictures?\b(?! style)|"
     r"\b(on all|of) \{n\} pictures?\b", "frame, for a count"),
    (r"\bnext to\b", "beside"),
    (r"\b(collapse|expand)(s|d)?\b", "fold, unfold"),
    (r"\btak(e|es|en) [^;:]{0,30}\bout\b", "remove"),
    (r"\bleave (the )?lightbox\b", "Close lightbox"),
    (r"\b(isn't|is not|not) reachable\b|\bunreachable\b|"
     r"\bcould not be reached\b", "offline, for a drive, root, or archive"),
    (r"\bchosen frames?\b|\bframes? chosen\b|\bchoose (the |two )?frames\b",
     "selected, for the grid's selection"),
    (r"\bremov\w* (this|the) look\b", "delete, when the file goes"),
    (r"\b(Library|Develop) (view|mode|tab)s?\b|"
     r"\b(Grid|Loupe|Compare|Lightbox|Cull)('s)? (two )?(module|mode|tab)s?\b|"
     r"\b(Edit|Effects|Film|Masks|Info) (module|view)s?\b",
     "the kinds: Library and Develop are modules, Grid to Cull views, "
     "Edit to Info tabs"),
    (r"\bjust\b", "nothing; drop it"),
]

CHECKS = []


def check(cid, tier, what, scope="all"):
    """`tier` is error or warn; `scope` new means only strings new or
    changed are judged (a style the catalog splits on today)."""
    def deco(f):
        CHECKS.append((cid, tier, scope, what, f))
        return f
    return deco


# Errors: no false hit on the whole catalog.

@check("ellipsis", "error", "three dots, never the … character")
def c_ellipsis(s, t):
    return "…" in t


@check("bang", "error", "no exclamation mark")
def c_bang(s, t):
    return "!" in t


@check("filler", "error", "no please, simply, sorry, successfully, oops")
def c_filler(s, t):
    return re.search(r"\b(please|simply|sorry|successful(ly)?|oops)\b", t, re.I)


@check("you", "error", "the app does not say you or your")
def c_you(s, t):
    return re.search(r"\byou(r|rs|rself|'re|'ll|'ve|'d)?\b", bare(t), re.I)


@check("contraction", "error", "no contractions: is not, cannot, could not")
def c_contraction(s, t):
    return re.search(r"\b\w+n't\b|\b(it|that|there|what|they|we|who)"
                     r"'(s|re|ll|ve|d)\b|\b(I'm|let's)\b", t, re.I)


@check("spelling", "error", "American spelling, grey excepted")
def c_spelling(s, t):
    return re.search(r"colour|behaviour|centre|licence|cancell|catalogue|"
                     r"favourite|analys|\bgray|organis|recognis|optimis|"
                     r"customis|initialis|normalis|synchronis|neighbour|"
                     r"artefact|whilst|amongst|metre\b|labell|modell|travell|"
                     r"greyscale", t, re.I)


@check("vocabulary", "error", "a word we do not use")
def c_banned(s, t):
    b = bare(t)
    for rx, use in BANNED:
        m = re.search(rx, b, re.I)
        if m:
            return f"{m.group(0)!r}: say {use}"
    return False


@check("quotes", "error", "straight double quotes only")
def c_quotes(s, t):
    return re.search(r"[“”‘’]", t) or re.search(r"(^|\s)'[^']+'(\s|$|[.,;:])", t)


@check("symbols", "error", "× for dimensions, — for an aside, never a spaced hyphen or –")
def c_symbols(s, t):
    return re.search(r"\d ?x\b|\} ?x ?\{| - |–", t)


@check("greycard", "error", "greycard is lowercase")
def c_name(s, t):
    return re.search(r"\b(Greycard|GreyCard|GREYCARD)\b", t)


@check("chord", "error", "chords in the order Ctrl, Alt, Shift, key")
def c_chord(s, t):
    return re.search(r"Shift\+(Ctrl|Alt)|Alt\+Ctrl|Ctrl \+|\+ ?Ctrl\b", t)


@check("status-period", "error", "a status line (lowercase start) has no final period")
def c_status_period(s, t):
    x = t.strip()
    return (x[:1].islower() and not x.startswith("greycard")
            and x.endswith(".") and not x.endswith("..."))


# Warnings: heuristics, for a person to judge.

@check("discouraged", "warn", "a word we usually say otherwise")
def c_discouraged(s, t):
    b = bare(t)
    for rx, use in DISCOURAGED:
        m = re.search(rx, b, re.I if "Library" not in rx else 0)
        if m:
            return f"{m.group(0)!r}: say {use}"
    return False


@check("log-words", "warn", "internals go to the log, not the window")
def c_log(s, t):
    return re.search(r"\b(panick\w*|panic|malformed|timed out|timed-out|"
                     r"error|invalid|exception|fatal|thread|VRAM|GiB|"
                     r"timing run|encountered|stack trace)\b", t, re.I)


@check("flag", "warn", "a command-line flag in the window")
def c_flag(s, t):
    return re.search(r"(^|[\s(])--[a-z]", t)


@check("oxford", "warn", "a list of three or more has a comma before and/or")
def c_oxford(s, t):
    for clause in re.split(r"[;:.()\n]", t):
        parts = clause.split(", ")
        two = (len(parts) == 2 and parts[0].strip()
               and not re.match(r"\s*(in|with|from|on|at|for|to|after)\b",
                                parts[0], re.I)
               and re.search(r"^\S+( \S+){0,2} (and|or) ", parts[1]))
        if len(parts) < 3 and not two:
            continue
        if any(re.match(r"\s*(and|or)\b", p) for p in parts[1:]):
            continue
        if re.match(r"\s*(in|with|from|on|at|for|to|after|by)\b", parts[-1]):
            continue
        if re.search(r"\b(and|or)\b", parts[-1]):
            return True
    return False


@check("sentence-case", "warn", "sentence case: no capital mid-way but a name")
def c_title_case(s, t):
    x = bare(t).lstrip()
    for m in re.finditer(r"\b([A-Z][a-z]+)\b", x):
        if m.start() == 0 or m.group(1) in NAMES:
            continue
        if x[:m.start()].rstrip().endswith((".", ":", "?", "(", "\n", "/")):
            continue
        return m.group(1)
    return False


@check("colon-case", "warn", "lowercase after a colon, unless a name")
def c_colon_case(s, t):
    for m in re.finditer(r": ([A-Z][a-z]+)\b", bare(t)):
        if m.group(1) not in NAMES:
            return m.group(1)
    return False


@check("sentences", "warn", "two sentences or more end with a period")
def c_sentences(s, t):
    x = t.strip()
    return (re.search(r"[a-z)]\. [A-Z]", x)
            and not re.search(r"(\.|\?|\.\.\.|: ?\{[a-z_]*\})$", x))


@check("hover", "warn", "a hover text of one sentence has no period")
def c_hover(s, t):
    x = t.strip()
    return (any(re.search(r"\b(hover|tooltip|tip)\b", c, re.I) for c in s.comments)
            and x.endswith(".") and not x.endswith("...")
            and not re.search(r"[.?] [A-Z]", x))


@check("plural", "warn", "a count {n} has a plural form")
def c_plural(s, t):
    return (not s.plural and re.search(
        r"\{n\} (?!(px|MB|KB|GB|s|ms|more|up|of|skipped|written|missing)\b)[a-z]+", t))


@check("count-noun", "warn", "a noun counted by a placeholder has a plural form")
def c_count_noun(s, t):
    return not s.plural and re.search(
        r"\{[a-z_]*\} (frames|files|pictures|raws|versions|rejects|copies|"
        r"sets|batches|folders|models|stars|sidecars|shapes|thumbnails)\b", t)


@check("length", "warn", "within the ceilings: title 16, label 28, status 100, sentence 150")
def c_length(s, t):
    x = t.strip()
    if re.fullmatch(r"[A-Z0-9 &/]+", x) and len(x) > 16:
        return "a section title over 16"
    if (x[:1].isupper() and not x.endswith((".", "?", "...")) and len(x.split()) <= 4
            and len(bare(x)) > 28):
        return "a label over 28"
    if x[:1].islower() and len(x) > 100:
        return "a status line over 100"
    if len(x) > 150:
        return "a text over 150"
    return False


@check("named", "warn", "two placeholders or more are named, not {}", "new")
def c_named(s, t):
    return len(re.findall(r"(?<!\{)\{\}(?!\})", t)) >= 2


@check("mixed", "warn", "no mix of {} and {name} in one string", "new")
def c_mixed(s, t):
    return (re.search(r"(?<!\{)\{\}(?!\})", t)
            and re.search(r"(?<!\{)\{[a-z_]+\}(?!\})", t))


@check("context", "warn", "a one-word noun-or-verb has a msgctxt or a translator comment", "new")
def c_context(s, t):
    return t in AMBIGUOUS and not s.ctx and not s.comments


@check("near-duplicate", "warn", "the same as another string but for case or a final period", "new")
def c_near(s, t):
    # Filled in by judge(): the other strings' normal forms.
    other = c_near.others.get(norm(t), set()) - {t}
    return bool(other) and not t.isupper() and not any(o.isupper() for o in other)


c_near.others = {}


def norm(t):
    return re.sub(r"(\.\.\.|\.)$", "", t.strip()).lower()


# ---------------------------------------------------------------- judging


def read_allow(path):
    """`check | the string | the reason`, one a line; `#` comments."""
    allow = {}
    if not os.path.exists(path):
        return allow
    with open(path, encoding="utf-8") as f:
        for no, line in enumerate(f, 1):
            line = line.rstrip("\n")
            if not line.strip() or line.lstrip().startswith("#"):
                continue
            parts = [p.strip() for p in line.split(" | ")]
            if len(parts) != 3 or not all(parts):
                raise SystemExit(f"{ALLOW}:{no}: want 'check | string | reason'")
            cid, text, _ = parts
            allow[(cid, text.replace("\\n", "\n"))] = no
    return allow


def judge(strings, all_strings, scope_new, allow):
    """The findings on `strings`: (tier, check, S, text, detail)."""
    c_near.others = {}
    for s in all_strings:
        for t in s.texts():
            c_near.others.setdefault(norm(t), set()).add(t)
    used, found = set(), []
    for s in strings:
        for t in s.texts():
            for cid, tier, scope, what, f in CHECKS:
                if scope == "new" and not scope_new:
                    continue
                hit = f(s, t)
                if not hit:
                    continue
                if (cid, t) in allow:
                    used.add((cid, t))
                    continue
                detail = hit if isinstance(hit, str) else what
                if not isinstance(hit, (str, bool)):
                    detail = f"{what} ({hit.group(0)!r})"
                found.append((tier, cid, s, t, detail))
    return found, used


def report(found, out=sys.stdout):
    gh = os.environ.get("GITHUB_ACTIONS") == "true"
    for tier, cid, s, t, detail in sorted(found, key=lambda x: (x[0], x[2].where)):
        word = "error" if tier == "error" else "warning"
        print(f"{word} [{cid}] {s.where}: {t!r}: {detail}", file=out)
        if gh:
            path, _, line = s.where.rpartition(":")
            msg = f"{t!r}: {detail}. See docs/ui-words.md.".replace("%", "%25")
            msg = msg.replace("\r", "%0D").replace("\n", "%0A")
            print(f"::{word} file={path},line={line},title=ui-words {cid}::{msg}", file=out)


def main():
    ap = argparse.ArgumentParser(description="Check the window's strings against docs/ui-words.md.")
    ap.add_argument("--base", default="origin/master",
                    help="judge strings new or changed since this ref (default origin/master)")
    ap.add_argument("--all", action="store_true", help="judge every string")
    ap.add_argument("--self-test", action="store_true", help="each check on small cases, then stop")
    args = ap.parse_args()
    if args.self_test:
        self_test()
        print("self-test passed")
        return 0

    allow = read_allow(os.path.join(ROOT, ALLOW))
    head = marks_of(tree_files())
    if args.all:
        strings, what = list(head.values()), "every string"
    else:
        files = ref_files(args.base)
        if files is None:
            print(f"cannot read {args.base}; fetch it, or pass --base <ref>", file=sys.stderr)
            return 2
        base = marks_of(files)
        strings = [s for k, s in head.items() if k not in base]
        what = f"strings new or changed since {args.base}"
    found, used = judge(strings, head.values(), not args.all, allow)
    report(found)
    errors = sum(1 for f in found if f[0] == "error")
    warns = len(found) - errors
    if args.all:
        for (cid, t), no in sorted(allow.items(), key=lambda x: x[1]):
            if (cid, t) not in used:
                print(f"warning: {ALLOW}:{no}: [{cid}] {t!r} is excused but no longer flagged; take the line out")
                warns += 1
    print(f"{len(strings)} {what}: {errors} errors, {warns} warnings; rules in docs/ui-words.md")
    return 1 if errors else 0


# ---------------------------------------------------------------- self-test

# Each check: a string it passes, and one it flags.
CASES = {
    "ellipsis": ("Export...", "Making the depth map…"),
    "bang": ("Done", "Done!"),
    "filler": ("Try again", "Please try again"),
    "you": ("{your_name}", "Your photos will not be affected."),
    "contraction": ("{name}'s files", "Don't ask again"),
    "spelling": ("Dark grey", "Colour"),
    "vocabulary": ("{sheet}, to {folder}", "No look directory on this machine."),
    "quotes": ('There is a look called "{new}" already.', "There is a look called ‘{new}’"),
    "symbols": ("{w} × {h}", "Vectorscope 2x zoom"),
    "greycard": ("Support greycard", "Support Greycard"),
    "chord": ("Ctrl+Shift+E", "Shift+Ctrl+E"),
    "status-period": ("greycard's faster copy; {license} license.", "nothing to export."),
    "discouraged": ("{}, beside each original", "{}, next to each original"),
    "log-words": ("the decode failed", "the decode panicked"),
    "flag": ("Sidecars are not written this run.", "This run writes no sidecars (--no-sidecars)"),
    "oxford": ("Rating, flag, or label", "Rating, flag or label"),
    "sentence-case": ("Merge to panorama", "Merge to Panorama"),
    "colon-case": ("Read-only: made with a newer greycard", "Error on the GPU: Disabling it"),
    "sentences": ("Groups under 20 frames borrow. None are skipped.", "Groups borrow. None are skipped"),
    "hover": ("Stands the crop up, or lays it down", "Stands the crop up, or lays it down."),
    "plural": ("{n} px", "; the {n} with an adaptive setting on are left out"),
    "count-noun": ("{done} of {total}", "{done} of {total} files"),
    "length": ("CAMERA PROFILE", "OUTPUT SHARPENING TOO"),
    "named": ("{done} of {total}", "{} of {}"),
    "mixed": ("Move {n} frame to {folder}", "Move {n} frame to {}"),
    "context": ("Move", "Rename"),
    "near-duplicate": ("Unique words", "Export."),
}


def self_test():
    ids = {c[0] for c in CHECKS}
    assert set(CASES) == ids, ("checks without a case", ids ^ set(CASES))
    hover = ["Crop section: the orientation button's hover text"]
    others = [S(None, "Export", None, "x:1")]
    for cid, tier, scope, what, f in CHECKS:
        good, bad = CASES[cid]
        for text, want in ((good, False), (bad, True)):
            s = S(None, text, None, "x.slint:1",
                  hover if cid == "hover" else (["comment"] if text == "Move" else []))
            found, _ = judge([s], [s] + others, True, {})
            got = any(x[1] == cid for x in found)
            assert got == want, (cid, text, want, found)
    # A plural form excuses a count; a msgctxt excuses an ambiguous word.
    found, _ = judge([S(None, "{n} frame", "{n} frames", "x:1")], [], True, {})
    assert not found, found
    found, _ = judge([S("flag", "Reject", None, "x:1")], [], True, {})
    assert not found, found
    # The base tier only judges the new-only checks on new strings.
    found, _ = judge([S(None, "{} of {}", None, "x:1")], [], False, {})
    assert not found, found
    # An allowed string is passed, and counted as used.
    found, used = judge([S(None, "Colour", None, "x:1")], [], True, {("spelling", "Colour"): 1})
    assert not found and used == {("spelling", "Colour")}, (found, used)
    # The readers: a mark, its comment, and its key against a base.
    files = [("a.slint", 'Text {\n    // Crop section: a hover text\n'
              '    text: @tr("Stands it up.");\n}\n'),
             ("b.rs", 'let s = tr!("{n} frame" | "{n} frames" % n);\n')]
    got = marks_of(files)
    assert set(got) == {(None, "Stands it up.", None),
                        (None, "{n} frame", "{n} frames")}, got
    assert got[(None, "Stands it up.", None)].comments == ["Crop section: a hover text"]
    base = marks_of(files[:1])
    new = [s for k, s in got.items() if k not in base]
    assert [s.msgid for s in new] == ["{n} frame"], new


if __name__ == "__main__":
    sys.exit(main())
