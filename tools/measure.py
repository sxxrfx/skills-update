#!/usr/bin/env python3
"""Times the old and the new program in turn, in throwaway homes with stand-ins for every tool. About a minute.

    tools/measure.py            waits until the computer is at least half idle, then measures and prints JSON
    tools/measure.py --now      does not wait

The old one is the script at the tag pre-v2-2026-12-25, and needs Node. Every number is a median with its range. Before
each run the home is put back to the same start, and after it the disk is checked, so a run that did nothing cannot count.
"""
import json, os, re, shutil, statistics, subprocess, sys, tempfile, threading, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
STAND_IN = f"{ROOT}/target/release/examples/stand_in"
NEW = f"{ROOT}/target/release/skills-update"
SLOW = 250
# What is timed: the home, how long each tool takes, the runs, the arguments, how many skills have to be new afterwards.
SCENES = {
    "start": ("empty", 0, 15, ["help"], None),
    "nothing new": ("quiet", 0, 7, [], 0),
    "four new, the first run ever": ("quiet", 0, 7, [], 4),
    f"nothing new, every tool takes {SLOW} ms": ("quiet", SLOW, 5, [], 0),
}


def idle():
    """How much of the processor is free, in percent, over one second."""
    out = subprocess.run(["top", "-l", "2", "-s", "1", "-n", "0"], capture_output=True, text=True).stdout
    return float(re.findall(r"([\d.]+)% idle", out)[-1])


def home(base, scene, slow, fresh):
    d = tempfile.mkdtemp(dir=base) + "/world"
    subprocess.run([STAND_IN, "make", d, scene], check=True)
    if fresh == 0:
        # Yesterday's run, which is what most runs come after. The old one keeps no notes, so it makes no difference to it.
        run([NEW], d)
    if slow:
        with open(f"{d}/world/rules", "a") as f:
            f.writelines(f"{words} => slow {slow}\n" for words in ("claude ", "codex ", "gemini ", "pnpm ", "gh skill", " pull ", " ls-remote "))
    subprocess.run(["cp", "-cR", f"{d}/home", f"{d}/fresh"], check=True)
    return d


def disk(d):
    return json.loads(subprocess.run([STAND_IN, "check", d], capture_output=True, text=True, check=True).stdout)


def again(d):
    shutil.rmtree(f"{d}/home")
    subprocess.run(["cp", "-cR", f"{d}/fresh", f"{d}/home"], check=True)
    open(f"{d}/world/calls", "w").close()


def run(command, d):
    """Milliseconds, and the most memory the program itself held, without the tools it starts."""
    env = {"HOME": f"{d}/home", "STAND_IN": f"{d}/world", "PATH": f"{d}/bin:/usr/bin:/bin", "SKILLS_UPDATE_PATH": f"{d}/bin", "GIT_CONFIG_GLOBAL": "/dev/null", "TERM": "dumb"}
    most, over = [0], threading.Event()
    began = time.perf_counter()
    p = subprocess.Popen(command, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)

    def look():
        while not over.wait(0.1):
            most[0] = max(most[0], int(subprocess.run(["ps", "-o", "rss=", "-p", str(p.pid)], capture_output=True, text=True).stdout.strip() or 0))

    watcher = threading.Thread(target=look)
    watcher.start()
    said = p.communicate(timeout=120)[0]
    took = (time.perf_counter() - began) * 1000
    over.set()
    watcher.join()
    return took, most[0] / 1024, said


def summary(values):
    return {"median": round(statistics.median(values), 1), "range": [round(min(values), 1), round(max(values), 1)], "runs": len(values)}


def main():
    calm, base, result = [idle()], tempfile.mkdtemp(prefix="measure-", dir=os.environ.get("TMPDIR")), {}
    while "--now" not in sys.argv and calm[-1] < 50:
        time.sleep(5)
        calm = [idle()]
    try:
        old, node = f"{base}/old-skills-update", shutil.which("node")
        with open(old, "wb") as f:
            f.write(subprocess.run(["git", "-C", ROOT, "show", "pre-v2-2026-12-25:bin/skills-update"], check=True, capture_output=True).stdout)
        programs = {"old": [node, old], "new": [NEW]}
        memory = {k: [] for k in programs}
        for name, (scene, slow, times, args, fresh) in SCENES.items():
            d, took = home(base, scene, slow, fresh), {k: [] for k in programs}
            for _ in range(times):
                for k, command in programs.items():
                    again(d)
                    before = disk(d) if fresh is not None else {}
                    ms, mb, said = run(command + args, d)
                    if fresh is not None:
                        after, calls = disk(d), sum(1 for _ in open(f"{d}/world/calls"))
                        changed = [s for s in after if after[s] != before[s]]
                        assert calls > 5 and len(changed) == fresh and not any("BROKEN" in v for v in after.values()), f"{k}, {name}: {calls} calls, {changed}\n{said}"
                    took[k].append(ms)
                    if slow:
                        memory[k].append(mb)
            result[f"{name}, ms"] = {k: summary(v) for k, v in took.items()}
            calm.append(idle())
        result["memory, MB"] = {k: summary(v) for k, v in memory.items()}
        real = os.path.realpath(node)
        result["size, KB"] = {"old script": round(os.path.getsize(old) / 1000, 1), "the Node folder it needs": round(int(subprocess.run(["du", "-sk", os.path.dirname(os.path.dirname(real))], capture_output=True, text=True).stdout.split()[0]) * 1.024), "new": round(os.path.getsize(NEW) / 1000, 1)}
        result["processor idle between scenes, %"] = calm
        print(json.dumps(result, indent=2))
    finally:
        shutil.rmtree(base, ignore_errors=True)


main()
