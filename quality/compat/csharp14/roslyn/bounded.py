"""M3d.1: local, sequential Roslyn sessions. No background service."""
import os
from contextlib import ExitStack

from evaluate import request, worker

MIB = 1024 * 1024
RSS_TARGET = 256 * MIB
RECYCLE_AT = 208 * MIB
MAX_REQUESTS = 512
HEAP_BYTES = 96 * MIB


class Session:
    """Retire after the response, before starting another worker."""

    def __init__(self, command, lifetime=MAX_REQUESTS):
        if not 1 <= lifetime <= MAX_REQUESTS:
            raise ValueError("Invalid session lifetime")
        self.command = command
        self.lifetime = lifetime
        self.stack = ExitStack()
        self.process = None
        self.count = 0
        self.generation = 0

    def close(self):
        self.process = None
        self.stack.close()

    def analyze(self, folder, expected):
        return self._request(folder, expected)

    def _request(self, folder, expected, hashes=None):
        if self.process is None:
            env = dict(os.environ, DOTNET_GCHeapHardLimit=f"{HEAP_BYTES:X}")
            if "--graph" in self.command:
                env["DOTNET_PROCESSOR_COUNT"] = "4"
                env["DOTNET_GCConserveMemory"] = "9"
            self.process, _ = self.stack.enter_context(worker(self.command, env=env))
            self.generation += 1
            self.count = 0
        result = request(self.process, folder, expected, hashes)
        self.count += 1
        rss = result["rss_bytes"]
        if rss <= 0 or rss > RSS_TARGET:
            self.close()
            raise MemoryError(f"Worker RSS outside budget: {rss}")
        reason = None
        if rss >= RECYCLE_AT:
            reason = "rss"
        elif self.count >= self.lifetime:
            reason = "age"
        if reason:
            self.close()
        result.update(generation=self.generation, first=self.count == 1, retired=reason)
        return result
