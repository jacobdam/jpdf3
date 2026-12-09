"""Differential run (ADR 0041 Verification): random commands built from the words the old push
check and the new rule read; report every command only the old check blocks.
Run from the directory of the patched copy (mutants.py, Layout): python3 -I diff_run.py SEED COUNT"""
import random
import re
import sys

sys.path.insert(0, ".")
import guard  # noqa: E402  (the patched copy)

TAG = guard.TAG


def old_blocks(cmd):
    """main's force/delete part of the push loop, on both views, as check_text_rules ran it."""
    for c in (" ".join(cmd.split()), guard.flat_view(cmd)):
        for m in re.finditer(r"\bgit\s+push\b([^;&|]*)", c):
            args = m.group(1)
            if re.search(r"(\s|^)(-f|--force|--force-with-lease|--force-if-includes|--mirror|--delete|-d)(\s|=|$)", args) \
                    or re.search(r"\s\+\S", args):
                return True
    return False


def new_blocks(cmd):
    try:
        texts = guard.check_gh_posts(cmd)
    except guard.Block:
        return None  # blocked before either rule
    try:
        guard.check_push(guard.push_view(cmd, texts))
    except guard.Block:
        return True
    return False


WORDS = ("git_push git_push GIT_push git_push_--force git GIT Git \"git\" g''it /usr/bin/git push PUSH pu''sh \"push\" push-x -f -F --force --force-with-lease "
         "--force-with-lease=x --force-if-includes --mirror --delete -d -ud -uf +x +t/12-x :x :t/12-x origin "
         "t/12-x HEAD:t/12-x -u -- x ls echo ( ) (git push) $(x) `x` {a,b} ' \" \\ = x=y -C d").split(" ")
WORDS = tuple(w.replace("_", " ") for w in WORDS)
SEPS = (" ", " ", " ", " ", " ; ", " && ", " | ", "\n", "\\\n", "\t", ";", "&", "|")


def command(rng):
    n = rng.randint(1, 9)
    out = []
    for i in range(n):
        out.append(rng.choice(WORDS))
        if i < n - 1:
            out.append(rng.choice(SEPS))
    cmd = "".join(out)
    if rng.random() < 0.1:  # a single tagged gh post whose body holds the command
        cmd = "gh pr comment 5 --body '%s %s'" % (TAG, cmd.replace("'", ""))
    return cmd


def main():
    seed, count = int(sys.argv[1]), int(sys.argv[2])
    rng = random.Random(seed)
    only_old, post_only, both, only_new = [], 0, 0, 0
    for _ in range(count):
        cmd = command(rng)
        o, n = old_blocks(cmd), new_blocks(cmd)
        if n is None:
            continue
        if o and not n:
            if guard._SINGLE_GH_POST.fullmatch(guard.strip_inert_text(cmd, guard.check_gh_posts(cmd))):
                post_only += 1
            else:
                only_old.append(cmd)
        elif o and n:
            both += 1
        elif n:
            only_new += 1
    print("seed %d: %d commands, both block %d, only new %d, only old in a single post body %d, "
          "only old otherwise %d" % (seed, count, both, only_new, post_only, len(only_old)))
    for c in only_old[:10]:
        print("  ONLY OLD: %r" % c)


main()
