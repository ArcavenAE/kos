#!/usr/bin/env python3
"""Score the code graph trial from the files in this folder alone.

Usage: python3 score.py [--kit DIR] [--check]

Reads, under the kit folder (default: the folder holding this script):
  truth/<question>.txt           the answer key, one entry per line
  answers/round<N>/<arm>-<question>[-<run>].txt   one agent's answer
  usage/round<N>.tsv, usage/baseline.txt          token and time records

Arms: A is the grep arm, B is the graph arm.

An answer is correct when its set of non-empty lines equals the key's set.
Working tokens are the mean total tokens of an arm's runs, less the baseline
total (an agent that only replied "ready"), with the fraction dropped (10,159.5
prints as 10,159), which is how the reported figures were made. Time is the
mean wall time in seconds, rounded to one decimal. Standard library only.

--check compares the printed figures with expected.tsv and prints a GAP line
for each that differs; the exit status is 1 if any does. It never changes a
figure or the data to make them agree.
"""
import argparse, glob, os, sys

ARMS = (("A", "grep"), ("B", "graph"))
ROUNDS = (1, 2, 3)


def lines(path):
    with open(path, encoding="utf-8") as f:
        return {l.strip() for l in f if l.strip()}


def read_tsv(path):
    with open(path, encoding="utf-8") as f:
        return [l.rstrip("\n").split("\t") for l in f if l.strip()]


def question_of(arm, filename, rnd):
    """The key name for answers/roundN/<arm>-<question>[-<run>].txt."""
    stem = filename[len(arm) + 1:-len(".txt")]
    return stem.rsplit("-", 1)[0] if rnd > 1 else stem


def correctness(kit, rnd, arm):
    right = total = 0
    misses = []
    for path in sorted(glob.glob(os.path.join(kit, "answers", "round%d" % rnd, arm + "-*.txt"))):
        name = os.path.basename(path)
        key = question_of(arm, name, rnd)
        truth = lines(os.path.join(kit, "truth", key + ".txt"))
        got = lines(path)
        total += 1
        if got == truth:
            right += 1
        else:
            misses.append((name, sorted(truth - got), sorted(got - truth)))
    return right, total, misses


def baseline(kit):
    # one line: task, total tokens, turns, milliseconds, separated by spaces
    with open(os.path.join(kit, "usage", "baseline.txt"), encoding="utf-8") as f:
        return int(f.read().split()[1])


def usage(kit, rnd, arm, base):
    rows = [r for r in read_tsv(os.path.join(kit, "usage", "round%d.tsv" % rnd)) if r[0] == arm]
    # round 1 rows: arm task total turns ms; rounds 2 and 3: arm task run total turns ms
    tcol, mcol = (2, 4) if rnd == 1 else (3, 5)
    n = len(rows)
    tokens = sum(int(r[tcol]) for r in rows) / n - base
    secs = sum(int(r[mcol]) for r in rows) / n / 1000.0
    return n, tokens, secs


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--kit", default=os.path.dirname(os.path.abspath(__file__)))
    ap.add_argument("--check", action="store_true")
    args = ap.parse_args()
    kit = args.kit
    base = baseline(kit)
    figs = {}
    print("baseline total tokens (an agent that only replied ready): %d" % base)
    for rnd in ROUNDS:
        print("\nRound %d" % rnd)
        print("arm    correct   runs   working tokens   seconds")
        for arm, label in ARMS:
            right, total, misses = correctness(kit, rnd, arm)
            n, tokens, secs = usage(kit, rnd, arm, base)
            print("%-6s %d of %-3d  %-5d  %-15s  %.1f" % (label, right, total, n, format(int(tokens), ","), secs))
            figs[(rnd, label, "correct")] = "%d of %d" % (right, total)
            figs[(rnd, label, "tokens")] = format(int(tokens), ",")
            figs[(rnd, label, "seconds")] = "%.1f" % secs
            for name, missing, extra in misses:
                print("       miss %s: missing %s; extra %s" % (name, missing, extra))
    print("\nRound 1 is one run per question; rounds 2 and 3 are two runs per question.")
    if args.check:
        gaps = 0
        for row in read_tsv(os.path.join(kit, "expected.tsv")):
            rnd, label, metric, want = int(row[0]), row[1], row[2], row[3]
            got = figs.get((rnd, label, metric))
            if got != want:
                gaps += 1
                print("GAP round %d %s %s: expected %s, script gives %s" % (rnd, label, metric, want, got))
        print("check: %s" % ("all expected figures reproduced" if not gaps else "%d gap(s)" % gaps))
        return 1 if gaps else 0
    return 0


if __name__ == "__main__":
    sys.exit(main())
