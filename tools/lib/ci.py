import json
import sys
import time
import urllib.error
import urllib.request

project, commit, patience = sys.argv[1], sys.argv[2], float(sys.argv[3])
PAUSE = 60


def ask(path):
    request = urllib.request.Request(
        f"https://api.github.com/repos/{project}/{path}", headers={"User-Agent": "ci-status"}
    )
    with urllib.request.urlopen(request, timeout=30) as answer:
        return json.load(answer)


def look():
    return ask(f"commits/{commit}/check-runs?per_page=100")["check_runs"]


def explain(check):
    for note in ask(f"check-runs/{check['id']}/annotations"):
        if note["annotation_level"] == "failure" and "exit code" not in note["message"]:
            for line in note["message"].splitlines()[:12]:
                print(f"    {line[:200]}")


def main():
    end = time.monotonic() + patience
    while True:
        checks = look()
        failed = [check for check in checks if check["conclusion"] not in (None, "success", "skipped", "neutral")]
        waiting = [check["name"] for check in checks if check["status"] != "completed"]
        if checks and not waiting or time.monotonic() >= end:
            break
        time.sleep(PAUSE)
    for check in failed:
        print(f"FAIL {check['name']}")
        explain(check)
    if failed:
        return 1
    if waiting or not checks:
        print(f"not finished: {', '.join(waiting) or 'no checks yet'}")
        return 2
    print(f"ok ci {commit[:7]}: {', '.join(sorted(check['name'] for check in checks))}")
    return 0


try:
    sys.exit(main())
except urllib.error.URLError as error:
    print(f"GitHub did not answer: {error}")
    sys.exit(3)
