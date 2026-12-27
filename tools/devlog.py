#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Refresh the counted part of docs/DEVLOG.md from Claude Code's session records and git.

    python3 tools/devlog.py

Claude Code deletes old session records (after 30 days by default), so each day's counts are also kept in
docs/devlog.json and a day never shrinks. Only counts and workflow names are written, never message text.
"""
import collections
import glob
import json
import os
import re
import subprocess
from datetime import datetime

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
MAIN = os.path.dirname(subprocess.check_output(
    ["git", "rev-parse", "--path-format=absolute", "--git-common-dir"], cwd=ROOT, text=True).strip())
RECORDS = os.path.expanduser("~/.claude/projects/") + re.sub(r"[^A-Za-z0-9]", "-", MAIN)
DATA, PAGE = os.path.join(ROOT, "docs/devlog.json"), os.path.join(ROOT, "docs/DEVLOG.md")
START, END = "<!-- stats:start -->", "<!-- stats:end -->"


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT, text=True)


def local(stamp):
    return datetime.fromisoformat(stamp.replace("Z", "+00:00")).astimezone()


def family(model):
    return next((f for f in ("fable", "opus", "sonnet", "haiku") if f in (model or "")), "other")


def files(pattern):
    # The main checkout, its worktrees, and folders such as rawflow-serve; not the separate rawflow-site repo.
    found = glob.glob(RECORDS + "*/" + pattern, recursive=True)
    return [f for f in found if not f[len(RECORDS):].startswith("-site")]


def scan():
    """Counts per day. A forked session repeats its parent's records, so everything is keyed by id first."""
    replies, tools, typed, sessions, agents = {}, {}, {}, set(), {}
    for path in files("**/*.jsonl"):
        name = os.path.basename(path)
        if name == "journal.jsonl":
            continue
        is_agent, stamps, models = "/subagents/" in path, [], collections.Counter()
        with open(path, errors="replace") as lines:
            for line in lines:
                if '"type":"user"' not in line and '"type":"assistant"' not in line:
                    continue
                try:
                    row = json.loads(line)
                except ValueError:
                    continue
                if row.get("type") not in ("user", "assistant") or not row.get("timestamp"):
                    continue
                at, msg = local(row["timestamp"]), row["message"]
                day = at.date().isoformat()
                if row["type"] == "assistant":
                    model = msg.get("model")
                    if model == "<synthetic>":
                        continue
                    stamps.append(at)  # replies only: a queued agent's prompt is stored long before it starts
                    models[family(model)] += 1
                    usage = msg.get("usage") or {}
                    old = replies.get(msg["id"])
                    # One reply is stored as several rows; the last has the full token count.
                    out = max(usage.get("output_tokens") or 0, old[2] if old else 0)
                    read = sum(usage.get(k) or 0 for k in (
                        "input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens"))
                    replies[msg["id"]] = (old[0] if old else day, family(model), out, max(read, old[3] if old else 0))
                    for block in msg.get("content") or []:
                        if block.get("type") == "tool_use":
                            tools.setdefault(block["id"], day)
                elif not is_agent:
                    origin = row.get("origin")
                    if isinstance(origin, dict) and origin.get("kind") == "human" and not row.get("isMeta"):
                        typed.setdefault(row["uuid"], day)
                if not is_agent:
                    sessions.add((day, name))
        if is_agent and stamps and models:
            agents[name] = (min(stamps).date().isoformat(), models.most_common(1)[0][0],
                            (max(stamps) - min(stamps)).total_seconds())

    days = collections.defaultdict(lambda: {
        "messages": 0, "sessions": 0, "replies": 0, "agents": {}, "agent_seconds": 0, "tool_calls": 0,
        "tokens_out": {}, "tokens_read": 0})
    for day in typed.values():
        days[day]["messages"] += 1
    for day, _ in sessions:
        days[day]["sessions"] += 1
    for day in tools.values():
        days[day]["tool_calls"] += 1
    for day, model, out, read in replies.values():
        d = days[day]
        d["replies"] += 1
        d["tokens_out"][model] = d["tokens_out"].get(model, 0) + out
        d["tokens_read"] += read
    for day, model, seconds in agents.values():
        d = days[day]
        d["agents"][model] = d["agents"].get(model, 0) + 1
        d["agent_seconds"] += round(seconds)
    return days


def workflows():
    runs = {}
    for path in files("**/workflows/wf_*.json"):
        with open(path) as f:
            r = json.load(f)
        if r.get("startTime"):
            runs[r["runId"]] = {
                "started": datetime.fromtimestamp(r["startTime"] / 1000).strftime("%Y-%m-%d %H:%M"),
                "name": r.get("workflowName", "?"), "status": r.get("status", "?"),
                "agents": r.get("agentCount", 0), "tool_calls": r.get("totalToolCalls", 0),
                "seconds": round(r.get("durationMs", 0) / 1000)}
    return runs


def commits():
    days, day = collections.defaultdict(lambda: [0, 0, 0]), None
    log = git("log", "--branches", "--no-merges", "--numstat", "--format=@%ad", "--date=short",
              "--", ".", ":!*.lock", ":!*package-lock.json")
    for line in log.splitlines():
        if line.startswith("@"):
            day = line[1:]
            days[day][0] += 1
        elif line and line[0].isdigit():
            added, removed, _ = line.split("\t", 2)
            days[day][1] += int(added)
            days[day][2] += int(removed)
    return days


def count(pattern, *paths):
    r = subprocess.run(["git", "grep", "-hcE", pattern, "HEAD", "--", *paths], cwd=ROOT, text=True, capture_output=True)
    return sum(int(n) for n in r.stdout.split())


def big(n):
    return f"{n / 1e9:.2f} B" if n >= 1e9 else f"{n / 1e6:.1f} M" if n >= 1e6 else f"{n / 1e3:.0f} k" if n >= 1e3 else str(n)


def hours(s):
    return f"{s / 3600:.1f} h"


def split(by_model, fmt=str):
    return ", ".join(f"{m.capitalize()} {fmt(n)}" for m, n in sorted(by_model.items(), key=lambda x: -x[1])) or "none"


def render(days, runs, git_days):
    zero = {"messages": 0, "sessions": 0, "replies": 0, "agents": {}, "agent_seconds": 0, "tool_calls": 0,
            "tokens_out": {}, "tokens_read": 0}
    rows, agents, out = [], collections.Counter(), collections.Counter()
    total = collections.Counter()
    for day in sorted(set(days) | set(git_days), reverse=True):
        d, (n, plus, minus) = days.get(day, zero), git_days.get(day, (0, 0, 0))
        agents.update(d["agents"])
        out.update(d["tokens_out"])
        for k in ("messages", "agent_seconds", "tool_calls", "tokens_read"):
            total[k] += d[k]
        total.update(commits=n, plus=plus, minus=minus)
        rows.append(f"| {day} | {d['messages']} | {sum(d['agents'].values())} | {hours(d['agent_seconds'])} | "
                    f"{d['tool_calls']:,} | {big(sum(d['tokens_out'].values()))} | {n} | +{plus:,} / −{minus:,} |")
    lines = [
        f"Counted on {datetime.now():%Y-%m-%d %H:%M} by `tools/devlog.py`. Don't edit this part by hand.", "",
        "### Whole project", "",
        "| | |", "|---|---|",
        f"| Messages from the owner | {total['messages']:,} |",
        f"| Agents started | {sum(agents.values()):,} ({split(agents)}) |",
        f"| Agent running time, added up | {hours(total['agent_seconds'])} |",
        f"| Workflow runs | {len(runs)} |",
        f"| Tool calls | {total['tool_calls']:,} |",
        f"| Tokens written | {big(sum(out.values()))} ({split(out, big)}) |",
        f"| Tokens read, mostly from cache | {big(total['tokens_read'])} |",
        f"| Commits, merges left out | {total['commits']:,} |",
        f"| Lines changed, lock files left out | +{total['plus']:,} / −{total['minus']:,} |",
        f"| Code on this branch | Rust {count('', '*.rs'):,} lines, Swift {count('', '*.swift'):,}, "
        f"TypeScript {count('', '*.ts', '*.tsx'):,} |",
        f"| Tests on this branch | Rust {count(r'^ *#[[](tokio::)?test', '*.rs'):,}, "
        f"Swift {count(r'^ *(@Test|func test)', 'mac/*.swift'):,} |", "",
        "### By day", "",
        "| Day | Owner messages | Agents | Agent time | Tool calls | Tokens written | Commits | Lines |",
        "|---|--:|--:|--:|--:|--:|--:|--:|", *rows, "",
        "### Workflow runs", "",
        "| Started | Workflow | Agents | Tool calls | Time | Ended as |", "|---|---|--:|--:|--:|---|",
        *(f"| {r['started']} | {r['name']} | {r['agents']} | {r['tool_calls']:,} | {hours(r['seconds'])} | {r['status']} |"
          for r in sorted(runs.values(), key=lambda r: r["started"], reverse=True)), "",
        "Agent time runs from an agent's first reply to its last and workflow time from start to end, so both include "
        "waiting for builds and for a blocked drive. Agents that ran side by side are added up. "
        "\"Completed\" means that the run ended, not that its work passed every check. "
        "Lines include presets, test data and generated files. Work done outside Claude Code is not counted."]
    return "\n".join(lines)


def main():
    saved = {"days": {}, "workflows": {}}
    if os.path.exists(DATA):
        with open(DATA) as f:
            saved = json.load(f)
    for day, d in scan().items():
        if d["replies"] >= saved["days"].get(day, {"replies": 0})["replies"]:
            saved["days"][day] = d
    saved["workflows"].update(workflows())
    with open(PAGE) as f:
        head, rest = f.read().split(START)
    page = head + START + "\n" + render(saved["days"], saved["workflows"], commits()) + "\n" + END + rest.split(END)[1]
    with open(DATA, "w") as f:
        json.dump(saved, f, indent=1, sort_keys=True)
        f.write("\n")
    with open(PAGE, "w") as f:
        f.write(page)


if __name__ == "__main__":
    main()
