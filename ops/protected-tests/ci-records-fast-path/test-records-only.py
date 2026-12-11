#!/usr/bin/env python3
"""Tests for ops/proposals/ci-records-fast-path.md (#564, ADR 0020 task 4) and
ops/proposals/protected-path-aliases.md part A (#817, audit 0008 CX.1: the PR's own diff).

usage: test-records-only.py CLASSIFIER WORKFLOW   (or cargo xtask protected-tests)

CLASSIFIER is ops/judge/records_only.py (or the proposal's copy), WORKFLOW is
.github/workflows/ci.yml (or a copy with ci.diff applied). Four parts:
1. the classifier on real git diffs: each records-only diff of ADR 0020's Verification prints
   `true`, each near miss `false`, each bad input exits 2;
2. the workflow's `Records only?` step (its `run:` block, run with bash) maps the classifier's
   results to the job output: only a clean `true` on a pull_request, for both the merge commit's
   diff and the PR head's diff against its one merge base, is `true`;
3. the `judge-verdict` gate step (its `run:` block) over a table of `needs` states;
4. the workflow's structure: the classifier runs from the base commit's checkout, every build,
   test and judge job is skipped only by the classifier's `true`, and exactly one job is named
   `judge-verdict`.
Scratch trees go under $SCRATCH when set, else the system temp directory. Needs git, bash and
python3 (3.9 or later). Exit 0 = every case passes.
"""
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile

FAILS = []
COUNT = [0]


def check(ok, what):
    COUNT[0] += 1
    if not ok:
        FAILS.append(what)
        print("FAIL:", what)


def git(repo, *args, **kw):
    env = dict(os.environ, GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@t", GIT_COMMITTER_NAME="t",
               GIT_COMMITTER_EMAIL="t@t", GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1")
    r = subprocess.run(["git", "-C", repo] + list(args), capture_output=True, env=env, **kw)
    if r.returncode != 0:
        raise RuntimeError("git %s: %s" % (" ".join(args), r.stderr.decode()))
    return r.stdout.decode().strip()


def write(repo, path, text="x\n", mode=None):
    full = os.path.join(repo, path)
    os.makedirs(os.path.dirname(full), exist_ok=True)
    with open(full, "w") as f:
        f.write(text)
    if mode:
        os.chmod(full, mode)


# The base tree: one of each kind of file a near miss can touch.
BASE_FILES = [
    "ops/journal/2026-11-28/0100-1-old.md",
    "ops/journal/2026-11-20.md",
    "ops/lessons/pending/README.md",
    "ops/lessons/pending/2026-11-28-0100-1-old.md",
    "ops/LESSONS.md",
    "ops/TICK.md",
    "crates/a/src/lib.rs",
]


def make_repo(root):
    repo = os.path.join(root, "src")
    os.makedirs(repo)
    git(repo, "init", "-q", "-b", "main")
    for p in BASE_FILES:
        write(repo, p)
    git(repo, "add", "-A")
    git(repo, "commit", "-q", "-m", "base")
    return repo, git(repo, "rev-parse", "HEAD")


def head_commit(repo, base, change):
    """A commit on BASE made by change(repo); returns its id and resets to BASE."""
    git(repo, "checkout", "-q", "--detach", base)
    change(repo)
    if not getattr(change, "index_only", False):
        git(repo, "add", "-A")
    git(repo, "commit", "-q", "--allow-empty", "-m", "head")
    sha = git(repo, "rev-parse", "HEAD")
    git(repo, "tag", "-f", "h-" + sha)  # so part 2's clones carry it
    git(repo, "checkout", "-q", "--detach", base)
    git(repo, "clean", "-qfdx")
    return sha


def add(*paths):
    return lambda r: [write(r, p, "new\n") for p in paths]


def edit(*paths):
    return lambda r: [write(r, p, "edited\n") for p in paths]


def chain(*fs):
    return lambda r: [f(r) for f in fs]


def rm(path):
    return lambda r: git(r, "rm", "-q", path)


def mv(a, b):
    return lambda r: git(r, "mv", a, b)


def symlink(path):
    def f(r):
        full = os.path.join(r, path)
        os.makedirs(os.path.dirname(full), exist_ok=True)
        os.symlink("target.md", full)
    return f


def gitlink(path):
    # a submodule entry (mode 160000) at a journal path, written straight into the index
    def f(r):
        git(r, "update-index", "--add", "--cacheinfo", "160000,%s,%s" % ("1" * 40, path))
    f.index_only = True
    return f


def index_add(path):
    # straight into the index, so a case-insensitive file system can't fold the path's case
    def f(r):
        blob = subprocess.run(["git", "-C", r, "hash-object", "-w", "--stdin"], input=b"x\n",
                              capture_output=True, check=True).stdout.decode().strip()
        git(r, "update-index", "--add", "--cacheinfo", "100644,%s,%s" % (blob, path))
    f.index_only = True
    return f


def chmod_x(path):
    def f(r):
        write(r, path, "edited\n", 0o755)
    return f


J = "ops/journal/2026-11-29/2330-564-fast-path.md"
L = "ops/lessons/pending/2026-11-29-2330-564-fast-path.md"
OLDJ = "ops/journal/2026-11-28/0100-1-old.md"

RECORDS = [  # (name, change): classifier prints true
    ("new journal file", add(J)),
    ("edited journal file", edit(OLDJ)),
    ("new pending lesson", add(L)),
    ("journal and lesson", add(J, L)),
    ("two journal files, two days", add(J, "ops/journal/2026-11-30/0001-x.md")),
    ("leap day, dotted name", add("ops/journal/2028-02-29/a.b-c_d.md")),
]

NEAR = [  # (name, change): classifier prints false
    ("journal file not ending .md", add("ops/journal/2026-11-29/2330-x.txt")),
    ("journal file .MD", add("ops/journal/2026-11-29/2330-x.MD")),
    ("journal one level deeper", add("ops/journal/2026-11-29/x/2330-x.md")),
    ("journal file with a suffix", add("ops/journal/2026-11-29/2330-x.md.txt")),
    ("journal directory named like a file", add("ops/journal/2026-11-29/a.md/b.md")),
    ("journal path under another directory", add("x/ops/journal/2026-11-29/2330-x.md")),
    ("journal file directly in ops/journal", add("ops/journal/2330-x.md")),
    ("undated directory", add("ops/journal/misc/2330-x.md")),
    ("not a real date", add("ops/journal/2026-13-01/2330-x.md")),
    ("not a leap day", add("ops/journal/2026-02-29/2330-x.md")),
    ("short date", add("ops/journal/2026-1-01/2330-x.md")),
    ("name starting with a dot", add("ops/journal/2026-11-29/.x.md")),
    ("name starting with a hyphen", add("ops/journal/2026-11-29/-x.md")),
    ("name starting with an underscore", add("ops/journal/2026-11-29/_x.md")),
    ("lesson name starting with a hyphen", add("ops/lessons/pending/-x.md")),
    ("name with a space", add("ops/journal/2026-11-29/a b.md")),
    ("capitalised directory", index_add("ops/Journal/2026-11-29/2330-x.md")),
    ("capitalised pending directory", index_add("ops/lessons/Pending/2026-11-29-x.md")),
    ("legacy day file edited", edit("ops/journal/2026-11-20.md")),
    ("legacy day file added", add("ops/journal/2026-11-29.md")),
    ("renamed journal file", mv(OLDJ, "ops/journal/2026-11-28/0101-1-new.md")),
    ("deleted journal file", rm(OLDJ)),
    ("journal file mode 100755 (new)", lambda r: write(r, J, "x\n", 0o755)),
    ("journal file mode change to 100755", chmod_x(OLDJ)),
    ("journal file symlink 120000", symlink(J)),
    ("journal path as a submodule 160000", gitlink(J)),
    ("pending README changed", edit("ops/lessons/pending/README.md")),
    ("pending readme.md added", index_add("ops/lessons/pending/readme.md")),
    ("pending Readme.md added", index_add("ops/lessons/pending/Readme.md")),
    ("pending lesson with a suffix", add("ops/lessons/pending/a.md.bak")),
    ("pending lesson path under another directory", add("docs/ops/lessons/pending/a.md")),
    ("pending lesson on base modified", edit("ops/lessons/pending/2026-11-28-0100-1-old.md")),
    ("pending lesson deleted", rm("ops/lessons/pending/2026-11-28-0100-1-old.md")),
    ("pending lesson one level deeper", add("ops/lessons/pending/x/a.md")),
    ("pending lesson not .md", add("ops/lessons/pending/a.txt")),
    ("pending lesson mode 100755", lambda r: write(r, L, "x\n", 0o755)),
    ("ops/LESSONS.md", edit("ops/LESSONS.md")),
    ("journal plus ops/LESSONS.md", chain(add(J), edit("ops/LESSONS.md"))),
    ("journal plus ops/TICK.md", chain(add(J), edit("ops/TICK.md"))),
    ("journal plus code", chain(add(J), edit("crates/a/src/lib.rs"))),
    ("lesson plus a new file beside it", add(L, "ops/lessons/x.md")),
    ("empty diff", lambda r: None),
]


def classify(classifier, repo, base, head):
    r = subprocess.run([sys.executable, "-I", classifier, "--repo", repo, base, head],
                       capture_output=True, text=True)
    return r.returncode, r.stdout, r.stderr


def part1(classifier, repo, base):
    for name, change in RECORDS:
        head = head_commit(repo, base, change)
        code, out, err = classify(classifier, repo, base, head)
        check(code == 0 and out == "true\n", "records: %s -> %r exit %d" % (name, out, code))
    for name, change in NEAR:
        head = head_commit(repo, base, change)
        code, out, err = classify(classifier, repo, base, head)
        check(code == 0 and out == "false\n", "near miss: %s -> %r exit %d" % (name, out, code))
        # each near miss but the empty diff fails on a changed path, not on an empty commit
        check(name == "empty diff" or "FULL" in err, "near miss: %s changed a path: %r" % (name, err))
    good = head_commit(repo, base, add(J))
    bad = [
        ("short sha", [base[:12], good]),
        ("unknown sha", ["0" * 40, good]),
        ("ref name", ["main", good]),
        ("option as sha", ["--output=x", good]),
    ]
    for name, (b, h) in bad:
        code, out, _ = classify(classifier, repo, b, h)
        check(code == 2 and out == "", "bad input: %s -> %r exit %d" % (name, out, code))
    r = subprocess.run([sys.executable, "-I", classifier, repo, base, good], capture_output=True, text=True)
    check(r.returncode == 2 and r.stdout == "", "usage: no --repo -> exit %d" % r.returncode)
    return good


def run_block(workflow_text, step_name):
    """The `run: |` block of the step named step_name, with the block's indent removed."""
    lines = workflow_text.split("\n")
    start = None
    for i, line in enumerate(lines):
        if line.strip() == "- name: %s" % step_name:
            start = i
            break
    if start is None:
        return None
    step_indent = len(lines[start]) - len(lines[start].lstrip())
    for j in range(start + 1, len(lines)):
        s = lines[j]
        ind = len(s) - len(s.lstrip())
        if s.strip() and ind <= step_indent:
            return None  # the next step, and no run block
        if s.strip() == "run: |":
            body_indent = ind + 2
            out = []
            for k in range(j + 1, len(lines)):
                t = lines[k]
                if t.strip() and len(t) - len(t.lstrip()) < body_indent:
                    break
                out.append(t[body_indent:])
            return "\n".join(out).rstrip("\n") + "\n"
    return None


def merge(repo, parents, tree_of=None):
    """A merge commit of parents with the tree of tree_of (default: the last parent), as
    GitHub's PR merge commit (the PR head on its base); tagged so part 2's clones carry it."""
    tree = git(repo, "rev-parse", (tree_of or parents[-1]) + "^{tree}")
    args = ["commit-tree", tree, "-m", "merge"]
    for p in parents:
        args += ["-p", p]
    sha = git(repo, *args)
    git(repo, "tag", "-f", "m-" + sha, sha)
    return sha


def part2(classifier, workflow_text, src, base, tmp):
    block = run_block(workflow_text, "Records only?")
    check(block is not None, "workflow has a `Records only?` run block")
    if block is None:
        return
    rec_head = head_commit(src, base, add(J))
    full_head = head_commit(src, base, chain(add(J), edit("ops/TICK.md")))
    records = merge(src, [base, rec_head])
    full = merge(src, [base, full_head])
    other = head_commit(src, base, edit("ops/TICK.md"))
    octopus = merge(src, [base, rec_head, other], tree_of=rec_head)  # records tree, PR head second

    def run(event, sha, head=rec_head, script=None, base_ref="main", default="main"):
        w = tempfile.mkdtemp(dir=tmp, prefix="step-")
        git(tmp, "clone", "-q", "--no-checkout", src, os.path.join(w, "pr"))
        judge = os.path.join(w, "judge", "ops", "judge")
        os.makedirs(judge)
        if script is None:
            shutil.copy(classifier, os.path.join(judge, "records_only.py"))
        elif script:
            with open(os.path.join(judge, "records_only.py"), "w") as f:
                f.write(script)
        out_file = os.path.join(w, "github_output")
        open(out_file, "w").close()
        env = dict(os.environ, EVENT=event, BASE_REF=base_ref, DEFAULT_BRANCH=default, HEAD_SHA=head,
                   GITHUB_SHA=sha, GITHUB_OUTPUT=out_file, GIT_CONFIG_GLOBAL=os.devnull,
                   GIT_CONFIG_NOSYSTEM="1")
        r = subprocess.run(["bash", "-e", "-c", block], cwd=w, env=env, capture_output=True, text=True)
        with open(out_file) as f:
            got = f.read()
        return r.returncode, got

    def expect(name, want, *a, **kw):
        code, got = run(*a, **kw)
        check(code == 0 and got == "records_only=%s\n" % want,
              "step: %s -> exit %d, output %r (want %s)" % (name, code, got, want))

    expect("records-only PR into main", "true", "pull_request", records)
    expect("records-only PR, default branch named trunk", "true", "pull_request", records,
           base_ref="trunk", default="trunk")
    expect("full PR", "false", "pull_request", full, head=full_head)
    expect("records diff on a push", "false", "push", records)
    expect("records diff on a schedule", "false", "schedule", records)
    expect("records diff, event pull_request_target", "false", "pull_request_target", records)
    expect("records PR on another base (stacked)", "false", "pull_request", records, base_ref="t/1-x")
    expect("records PR, base ref empty", "false", "pull_request", records, base_ref="", default="")
    expect("records PR, base ref main but default unknown", "false", "pull_request", records, default="")
    expect("merge of another head than the PR's", "false", "pull_request", records, head=other)
    expect("commit under test is not a merge", "false", "pull_request", rec_head)
    expect("octopus merge", "false", "pull_request", octopus)
    expect("unknown commit under test", "false", "pull_request", "1" * 40)
    expect("no classifier on the base", "false", "pull_request", records, script=False)
    expect("classifier prints true and exits 1", "false", "pull_request", records,
           script="import sys\nprint('true')\nsys.exit(1)\n")
    expect("classifier prints TRUE", "false", "pull_request", records, script="print('TRUE')\n")
    expect("classifier prints true twice", "false", "pull_request", records, script="print('true')\nprint('true')\n")
    expect("classifier prints ' true'", "false", "pull_request", records, script="print(' true')\n")
    # The classifier runs on two diffs: the merge commit against its first parent, and the PR
    # head against the merge base (here both start at base). Each fake prints true only for the
    # pairs listed.
    def only(*pairs):
        return ("import sys\nprint('true' if (sys.argv[3], sys.argv[4]) in %r else 'false')\n"
                % (list(pairs),))
    expect("classifier diffs the merge and the PR head", "true", "pull_request", records,
           script=only((base, records), (base, rec_head)))
    expect("classifier true on the merge only", "false", "pull_request", records,
           script=only((base, records)))
    expect("classifier true on the PR head only", "false", "pull_request", records,
           script=only((base, rec_head)))
    # #817 (audit 0008 CX.1): main already has an edit (other), and the PR makes the same edit
    # plus a journal file. The merge adds only the journal, the PR's own diff has the edit.
    main_rec = head_commit(src, other, add(J))  # main's tree plus the journal
    repeat = merge(src, [other, full_head], tree_of=main_rec)
    expect("PR repeats a change main has", "false", "pull_request", repeat, head=full_head)
    # The same PR after it merged main in: its own diff is the journal only.
    synced = merge(src, [rec_head, other], tree_of=main_rec)
    synced_merge = merge(src, [other, synced], tree_of=main_rec)
    expect("PR merged main in, own diff records", "true", "pull_request", synced_merge, head=synced)
    # A PR that merged main in and then changed code: the full run.
    synced_code = head_commit(src, synced, edit("crates/a/src/lib.rs"))
    code_merge = merge(src, [other, synced_code], tree_of=synced_code)
    expect("PR merged main in, then edited code", "false", "pull_request", code_merge, head=synced_code)
    # No merge base: a PR head on an unrelated root with the journal file.
    root = git(src, "commit-tree", git(src, "rev-parse", main_rec + "^{tree}"), "-m", "root")
    git(src, "tag", "-f", "r-" + root, root)
    unrelated = merge(src, [other, root], tree_of=main_rec)
    expect("no merge base", "false", "pull_request", unrelated, head=root)
    # Two merge bases (criss-cross): A and B both records on base; main is merge(B, A), the PR
    # head a journal file on merge(A, B). Each diff alone is records only.
    a = rec_head
    b = head_commit(src, base, add("ops/journal/2026-11-30/0002-b.md"))
    def real_merge(first, second):
        git(src, "checkout", "-q", "--detach", first)
        git(src, "merge", "-q", "--no-edit", second)
        sha = git(src, "rev-parse", "HEAD")
        git(src, "tag", "-f", "x-" + sha, sha)
        git(src, "checkout", "-q", "--detach", base)
        return sha
    main_x = real_merge(b, a)
    pr_x_base = real_merge(a, b)
    pr_x = head_commit(src, pr_x_base, add("ops/journal/2026-11-30/0003-c.md"))
    x_tree = head_commit(src, main_x, chain(add(J), add("ops/journal/2026-11-30/0002-b.md"),
                                             add("ops/journal/2026-11-30/0003-c.md")))
    criss = merge(src, [main_x, pr_x], tree_of=x_tree)
    bases = git(src, "merge-base", "--all", main_x, pr_x).split()
    check(len(bases) == 2, "criss-cross fixture has two merge bases: %r" % bases)
    expect("two merge bases", "false", "pull_request", criss, head=pr_x,
           script="print('true')\n")


GATE_CASES = [  # (name, classify result, records_only output, full verdict result, event, passes)
    ("full run passed", "success", "false", "success", "pull_request", True),
    ("full run passed on a push", "success", "false", "success", "push", True),
    ("full run failed", "success", "false", "failure", "pull_request", False),
    ("full run cancelled", "success", "false", "cancelled", "pull_request", False),
    ("full run skipped", "success", "false", "skipped", "pull_request", False),
    ("records only, full verdict skipped", "success", "true", "skipped", "pull_request", True),
    ("records only into another base", "success", "true", "skipped", "pull_request", False, "t/1-x"),
    ("records only, base ref empty", "success", "true", "skipped", "pull_request", False, ""),
    ("full run passed on another base", "success", "false", "success", "pull_request", True, "t/1-x"),
    ("records only on a push", "success", "true", "skipped", "push", False),
    ("records only, full verdict ran and passed", "success", "true", "success", "pull_request", False),
    ("records only, full verdict failed", "success", "true", "failure", "pull_request", False),
    ("classify failed, full verdict passed", "failure", "false", "success", "pull_request", False),
    ("classify failed, records only", "failure", "true", "skipped", "pull_request", False),
    ("classify cancelled", "cancelled", None, "skipped", "pull_request", False),
    ("classify skipped", "skipped", None, "skipped", "pull_request", False),
    ("no records_only output, full verdict passed", "success", None, "success", "pull_request", False),
    ("empty records_only output, full verdict passed", "success", "", "success", "pull_request", False),
    ("records_only TRUE", "success", "TRUE", "skipped", "pull_request", False),
]


def part3(workflow_text, tmp):
    block = run_block(workflow_text, "Full verdict passed, or records only")
    check(block is not None, "workflow has the gate's run block")
    if block is None:
        return
    for case in GATE_CASES:
        name, cres, ro, vres, event, passes = case[:6]
        base_ref = case[6] if len(case) > 6 else "main"
        outputs = {} if ro is None else {"records_only": ro}
        needs = {"classify": {"result": cres, "outputs": outputs}, "verdict": {"result": vres, "outputs": {}}}
        summary = os.path.join(tmp, "summary")
        open(summary, "w").close()
        env = dict(os.environ, NEEDS=json.dumps(needs), EVENT=event, BASE_REF=base_ref, DEFAULT_BRANCH="main",
                   GITHUB_STEP_SUMMARY=summary)
        r = subprocess.run(["bash", "-e", "-c", block], env=env, capture_output=True, text=True)
        check((r.returncode == 0) == passes, "gate: %s -> exit %d (want %s)" % (name, r.returncode,
                                                                                  "pass" if passes else "fail"))
        with open(summary) as f:
            said = "records only" in f.read()
        check(said == (passes and ro == "true"), "gate summary: %s -> records-only line %s" % (name, said))
    for broken in ("{}", "not json"):
        env = dict(os.environ, NEEDS=broken, EVENT="pull_request", BASE_REF="main", DEFAULT_BRANCH="main",
                   GITHUB_STEP_SUMMARY=os.devnull)
        r = subprocess.run(["bash", "-e", "-c", block], env=env, capture_output=True, text=True)
        check(r.returncode != 0, "gate: needs %r -> exit %d (want fail)" % (broken, r.returncode))


def jobs(workflow_text):
    """{job id: its lines} for the top-level jobs (two-space keys under `jobs:`)."""
    out, cur = {}, None
    inside = False
    for line in workflow_text.split("\n"):
        if line == "jobs:":
            inside = True
            continue
        if not inside:
            continue
        if line and not line.startswith(" ") and not line.startswith("#"):
            break
        m = re.fullmatch(r"  ([A-Za-z0-9_-]+):", line)
        if m:
            cur = m.group(1)
            out[cur] = []
        elif cur and line.startswith("    "):
            out[cur].append(line)
    return out


def key(lines, k):
    """The value of the job-level key k (four-space indent), or None."""
    for line in lines:
        m = re.fullmatch(r"    %s: (.*)" % re.escape(k), line)
        if m:
            return m.group(1)
    return None


SKIP = "needs.classify.outputs.records_only != 'true'"


def part4(workflow_text):
    js = jobs(workflow_text)
    check(re.search(r"(?m)^  JUDGE_REF: \$\{\{ github\.event\.pull_request\.base\.sha \|\| github\.sha \}\}$",
                    workflow_text) is not None, "JUDGE_REF is the base commit")
    cl = js.get("classify") or []
    check(bool(cl), "a classify job exists")
    text = "\n".join(cl)
    check("ref: ${{ env.JUDGE_REF }}" in text and "path: judge" in text, "classify checks out the judge at the base")
    check(key(cl, "needs") is None, "classify depends on no job")
    check("records_only: ${{ steps.classify.outputs.records_only }}" in text, "classify exports the step's output")
    check("fetch-depth: 0" in text, "classify fetches the full history (the merge base)")
    for env_line in ("EVENT: ${{ github.event_name }}", "BASE_REF: ${{ github.event.pull_request.base.ref }}",
                     "DEFAULT_BRANCH: ${{ github.event.repository.default_branch }}",
                     "HEAD_SHA: ${{ github.event.pull_request.head.sha }}"):
        check(re.search(r"(?m)^          %s$" % re.escape(env_line), text) is not None, "classify step env %s" % env_line)
    block = run_block(workflow_text, "Records only?") or ""
    check("judge/ops/judge/records_only.py --repo pr " in block, "the step runs the base commit's classifier")
    check('merge-base --all "$p1" "$p2"' in block, "the step finds every merge base")
    check('records_only.py --repo pr "$p1" "$GITHUB_SHA"' in block, "the step classifies the merge")
    check('records_only.py --repo pr "$mb" "$p2"' in block, "the step classifies the PR head")
    check("pr/ops/judge" not in block and "pr/ops/proposals" not in block, "the step runs no classifier from the PR")
    for job in ("reference", "selftest", "policy", "untrusted", "untrusted-test", "untrusted-run", "project-linux",
                "project-macos"):
        lines = js.get(job)
        check(lines is not None, "job %s exists" % job)
        if lines is None:
            continue
        needs = key(lines, "needs") or ""
        check(re.fullmatch(r"classify|\[(.*, )?classify(, .*)?\]", needs) is not None, "%s needs classify" % job)
        cond = key(lines, "if") or ""
        check(SKIP in cond and "always()" not in cond and "||" not in cond, "%s skips only on records only: %r" % (job, cond))
    v = js.get("verdict") or []
    check(key(v, "name") == "judge-verdict (full)", "the full verdict is renamed")
    check(key(v, "if") == "always() && " + SKIP, "the full verdict runs on every full run")
    vneeds = key(v, "needs") or ""
    for job in ("classify", "reference", "selftest", "policy", "untrusted", "untrusted-test", "untrusted-run",
                "project-linux", "project-macos"):
        check(re.search(r"[\[ ]%s[,\]]" % re.escape(job), vneeds) is not None, "verdict needs %s" % job)
    g = js.get("verdict-gate") or []
    check(key(g, "name") == "judge-verdict", "the gate is named judge-verdict")
    check(key(g, "if") == "always()", "the gate always runs")
    check(key(g, "needs") == "[classify, verdict]", "the gate needs classify and the full verdict")
    gtext = "\n".join(g)
    for env_line in ("NEEDS: ${{ toJSON(needs) }}", "EVENT: ${{ github.event_name }}",
                     "BASE_REF: ${{ github.event.pull_request.base.ref }}",
                     "DEFAULT_BRANCH: ${{ github.event.repository.default_branch }}"):
        check(re.search(r"(?m)^          %s$" % re.escape(env_line), gtext) is not None, "gate env %s" % env_line)
    named = [j for j, lines in js.items() if key(lines, "name") == "judge-verdict"]
    check(named == ["verdict-gate"], "exactly one job is named judge-verdict: %r" % named)
    others = set(js) - {"classify", "reference", "selftest", "policy", "untrusted", "untrusted-test",
                        "untrusted-run", "project-linux", "project-macos", "project-nightly", "verdict", "verdict-gate", "pages"}
    check(not others, "no job this test doesn't know: %r" % sorted(others))
    nightly = key(js.get("project-nightly") or [], "if") or ""
    check(nightly == "github.event_name == 'schedule' || github.event_name == 'workflow_dispatch'",
          "project-nightly runs only on schedule and dispatch")


def main(argv):
    if len(argv) != 2:
        print(__doc__.strip().splitlines()[2], file=sys.stderr)
        return 2
    classifier, workflow = (os.path.abspath(a) for a in argv)
    with open(workflow) as f:
        workflow_text = f.read()
    tmp = tempfile.mkdtemp(prefix="records-only-", dir=os.environ.get("SCRATCH") or None)
    try:
        src, base = make_repo(tmp)
        part1(classifier, src, base)
        part2(classifier, workflow_text, src, base, tmp)
        part3(workflow_text, tmp)
        part4(workflow_text)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    print("%d checks, %d failed" % (COUNT[0], len(FAILS)))
    return 1 if FAILS else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
