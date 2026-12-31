"""Offline integration controls using the same absolute dotnet command as reproduce.py."""
import os
import sys
import tempfile
from contextlib import closing
from pathlib import Path
from unittest.mock import patch

import bounded
from bounded import Session


def verify(folder, command):
    source = folder / "Control.cs"
    original = os.environ.get("DOTNET_GCHeapHardLimit")
    with closing(Session(command, lifetime=2)) as session:
        for generation in range(1, 4):
            source.write_text('public class C { public int Value => "bad"; }\n')
            before = session.analyze(folder, ["CS0029"])
            child = session.process
            source.write_text("public class C { public int Value => 1; }\n")
            after = session.analyze(folder, [])
            if before["generation"] != generation or after["retired"] != "age":
                raise AssertionError("Wrong retirement boundary")
            if child.poll() != 0 or session.process is not None:
                raise AssertionError("Retired process is still active")
        with patch.object(bounded, "RECYCLE_AT", 1):
            result = session.analyze(folder, [])
            if result["retired"] != "rss" or session.process is not None:
                raise AssertionError("RSS retirement failed")
        source.write_text("public class C { public int Value => missing; }\n")
        session.analyze(folder, ["CS0103"])
        child = session.process
    if child.poll() != 0 or os.environ.get("DOTNET_GCHeapHardLimit") != original:
        raise AssertionError("Worker escaped its session")
    reject_over_budget(folder, command)


def reject_over_budget(folder, command):
    with patch.object(bounded, "RSS_TARGET", 1), closing(Session(command)) as limited:
        try:
            limited.analyze(folder, ["CS0103"])
        except MemoryError:
            if limited.process is not None:
                raise AssertionError("Over-budget worker still active") from None
        else:
            raise AssertionError("An over-budget reply was accepted")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as temp:
        verify(Path(temp), sys.argv[1:])
