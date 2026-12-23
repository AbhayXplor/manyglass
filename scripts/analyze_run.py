#!/usr/bin/env python3
"""Quick quality readout of one exported Manyglass run.

Usage:
    manyglass export <run-id> --out run.json
    python scripts/analyze_run.py run.json

Shows action mix, ignored turns (and why), model deltas, stance changes,
outcome, and the first posts. Use it to spot parse failures and dead crowds.
"""

import json
import sys
from collections import Counter


def main(path: str) -> None:
    with open(path, encoding="utf-8") as handle:
        data = json.load(handle)
    result = data.get("result", data)
    agents = result["agents"]
    actions = result["actions"]

    kinds = Counter(a["kind"] for a in actions)
    ignored = [a for a in actions if a["kind"] == "ignore"]
    ignore_reasons = Counter(a["why"] for a in ignored)
    engaged = [a for a in actions if a["kind"] != "ignore"]
    deltas = [a["delta"] for a in engaged]

    timeline = [(t["round"], round(t["mean_stance"], 1)) for t in result["timeline"]]
    print(f"Title: {result['title']}")
    print(f"Model: {result['model']}  Seed: {result['seed']}  Rounds: {result['rounds']}")
    print(f"Outcome: {result['outcome']}  Final mean view: {result['final_mean_stance']:.1f}")
    print(f"Timeline: {timeline}")
    print()
    print(f"Turns: {len(actions)}  Actions: {dict(kinds)}")
    rate = 100.0 * len(ignored) / len(actions) if actions else 0.0
    print(f"Parsed as ignore: {len(ignored)} ({rate:.1f}%)")
    for reason, count in ignore_reasons.most_common(5):
        print(f"  {count:>3}  {reason!r}")
    if deltas:
        nonzero = sum(1 for d in deltas if abs(d) > 0.01)
        print(
            f"Deltas on engaged turns: {nonzero} nonzero of {len(deltas)}"
            f"  sum {sum(deltas):+.1f}  min {min(deltas):+.1f}  max {max(deltas):+.1f}"
        )
    print()
    print("Agents:")
    for agent in agents:
        moved = agent["stance_end"] - agent["stance_start"]
        print(
            f"  {agent['name']:<14} {agent['group']:<12}"
            f" {agent['stance_start']:>5.0f} -> {agent['stance_end']:>5.1f}"
            f" ({moved:+.1f})  influence {agent['influence']:>4.0f}"
        )
    print()
    print("Posts (first 8):")
    for post in result["posts"][:8]:
        author = agents[post["agent"]]["name"]
        print(f"  r{post['round']} #{post['id']} {author} ({post['kind']}, {post['likes']} likes): {post['text'][:120]}")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        print(__doc__)
        sys.exit(2)
    main(sys.argv[1])
