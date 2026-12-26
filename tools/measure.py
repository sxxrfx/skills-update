#!/usr/bin/env python3
"""Times the old and the new program in turn, in throwaway homes with stand-ins for every tool.

    tools/measure.py            both, about a minute and a half
    tools/measure.py old        only the old one, from the tag pre-v2-2026-12-25

Every number is a median with its range. Each run starts from the same home, put back between runs.
"""
import json, os, shutil, statistics, subprocess, sys, tempfile, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
STAND_IN = f"{ROOT}/target/release/examples/stand_in"
NEW = f"{ROOT}/target/release/skills-update"


def home(base, name, scene, slow_ms=0):
    d = f"{base}/{name}"
    subprocess.run([STAND_IN, "make", d, scene], check=True)
    if slow_ms:
        with open(f"{d}/world/rules", "a") as f:
            for words in ("claude ", "codex ", "gemini ", "pnpm ", "gh skill", " pull ", " ls-remote "):
                f.write(f"{words} => slow {slow_ms}\n")
    subprocess.run(["cp", "-cR", f"{d}/home", f"{d}/fresh"], check=True)
    return d


def env(d):
    return {"HOME": f"{d}/home", "STAND_IN": f"{d}/world", "PATH": f"{d}/bin:/usr/bin:/bin", "GIT_CONFIG_GLOBAL": "/dev/null", "TERM": "dumb"}


def again(d):
    shutil.rmtree(f"{d}/home")
    subprocess.run(["cp", "-cR", f"{d}/fresh", f"{d}/home"], check=True)


def timed(command, d):
    began = time.perf_counter()
    done = subprocess.run(command, env=env(d), stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    return (time.perf_counter() - began) * 1000, done


def peak(command, d):
    """The most memory the program itself held during a slow run, sampled, without the tools it starts."""
    p = subprocess.Popen(command, env=env(d), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    most = 0
    while p.poll() is None:
        out = subprocess.run(["ps", "-o", "rss=", "-p", str(p.pid)], capture_output=True, text=True).stdout.strip()
        most = max(most, int(out or 0))
        time.sleep(0.02)
    return most / 1024


def main():
    which = sys.argv[1:] or ["old", "new"]
    base = tempfile.mkdtemp(prefix="measure-", dir=os.environ.get("TMPDIR"))
    try:
        old = f"{base}/old-skills-update"
        with open(old, "wb") as f:
            f.write(subprocess.run(["git", "-C", ROOT, "show", "pre-v2-2026-12-25:bin/skills-update"], check=True, capture_output=True).stdout)
        node = shutil.which("node")
        programs = {"old": [node, old], "new": [NEW]}
        programs = {k: v for k, v in programs.items() if k in which}
        scenes = {
            "start": (home(base, "start", "empty"), 15, ["help"]),
            "20 skills, tools answer at once": (home(base, "quick", "quiet"), 7, []),
            "20 skills, 5 of them new, tools answer at once": (home(base, "news", "usual"), 7, []),
            "20 skills, every tool takes 0.5 s": (home(base, "slow", "quiet", 500), 5, []),
        }
        result = {}
        for scene, (d, times, args) in scenes.items():
            took = {k: [] for k in programs}
            for _ in range(times):
                for k, command in programs.items():
                    again(d)
                    open(f"{d}/world/calls", "w").close()
                    ms, done = timed(command + args, d)
                    text = done.stdout.decode()
                    calls = sum(1 for _ in open(f"{d}/world/calls"))
                    if args != ["help"]:
                        assert calls > 5, f"{k} did no work: {text}"
                        state = json.loads(subprocess.run([STAND_IN, "check", d], capture_output=True, text=True).stdout)
                        assert not [v for v in state.values() if "BROKEN" in v], state
                    took[k].append(ms)
            for k, all_ms in took.items():
                result.setdefault(scene, {})[k] = {"median_ms": round(statistics.median(all_ms), 1), "range_ms": [round(min(all_ms), 1), round(max(all_ms), 1)], "runs": len(all_ms)}
        d = scenes["20 skills, every tool takes 0.5 s"][0]
        for k, command in programs.items():
            seen = []
            for _ in range(3):
                again(d)
                seen.append(peak(command, d))
            result.setdefault("memory", {})[k] = {"median_mb": round(statistics.median(seen), 1), "range_mb": [round(min(seen), 1), round(max(seen), 1)], "runs": 3}
        size = result["installed size"] = {}
        if "old" in programs:
            real = os.path.realpath(node)
            size["old"] = {"script_kb": round(os.path.getsize(old) / 1000, 1), "node_program_mb": round(os.path.getsize(real) / 1e6, 1)}
        if "new" in programs:
            size["new"] = {"program_kb": round(os.path.getsize(NEW) / 1000, 1)}
        result["load"] = os.getloadavg()[0]
        print(json.dumps(result, indent=2))
    finally:
        shutil.rmtree(base, ignore_errors=True)


main()
