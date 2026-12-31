"""Run the release CLI sequentially on one private comparison snapshot."""
import argparse
import json
import statistics
import subprocess
import time
from pathlib import Path

from compare import compare


def measure(binary, root, profile):
    start = time.perf_counter()
    result = subprocess.run([binary, "scan", root, "--profile", profile],
                            stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
    elapsed = time.perf_counter() - start
    if result.returncode not in (0, 1, 3) or "Informe: " not in result.stderr:
        raise RuntimeError(f"Scan failed: {profile}")
    folder = Path(result.stderr.split("Informe: ")[-1].strip()).parent
    report = json.loads((folder / "result.json").read_text())
    if report["quality_profile"] != profile or not report["files"]:
        raise ValueError("Unexpected profile or empty inventory")
    return elapsed, report


def run(binary, folder):
    reference = json.loads((folder / "sonar-issues.json").read_text())
    profiles = ["default", "focused", "extended"]
    samples = {p: [] for p in profiles}
    inventory = None
    results = {}
    for index in range(3):
        for profile in profiles[index:] + profiles[:index]:
            elapsed, report = measure(binary, folder / "src", profile)
            files = {f["path"]: f["sha256"] for f in report["files"]}
            if inventory is not None and files != inventory:
                raise RuntimeError("Different input inventories")
            inventory = files
            groups = compare(report, reference)
            if profile in results and groups != results[profile]:
                raise RuntimeError("Different findings between repetitions")
            results[profile] = groups
            samples[profile].append(round(elapsed, 3))
    for profile, times in samples.items():
        counts = [sum(group.values()) for group in results[profile]]
        print(profile, len(inventory), times, statistics.median(times), counts)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("folder", type=Path)
    args = parser.parse_args()
    run(args.binary.resolve(), args.folder.resolve())
