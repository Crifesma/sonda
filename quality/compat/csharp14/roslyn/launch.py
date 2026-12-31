"""Start the verified scanner while loading the optional adapter."""
import os
import subprocess
import sys


def run():
    if len(sys.argv) != 3 or sys.argv[1] != "scan" or sys.argv[2].startswith("-"):
        from semantic import main
        return main()
    root = os.path.realpath(sys.argv[2], strict=True)
    with subprocess.Popen([os.environ["QUALITY_BIN"], "scan", root],
                          stdout=subprocess.DEVNULL, stderr=subprocess.PIPE,
                          text=True) as native:
        try:
            from semantic import one_shot
            return one_shot(root, native)
        finally:
            if native.poll() is None:
                native.kill()


if __name__ == "__main__":
    try:
        sys.exit(run())
    except (KeyError, ValueError, OSError, RuntimeError, MemoryError, subprocess.TimeoutExpired) as error:
        sys.exit(f"Análisis incompleto: {error}")
