"""Optional offline CLI for the M3d synthetic .NET 10 experiment."""
import argparse
import json
import os
import sys
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from pathlib import Path

from bounded import Session
from diagnostics import publish
from evaluate import native_scan, fields, read_report
from relations import GRAPH, QUERIES, inventory, query, snapshot

SUMMARY = "SEMANTIC.md"


class GraphSession(Session):
    """Keep one graph generation; discard it on any project manifest change."""

    previous = None
    response = None

    def close(self):
        self.previous = self.response = None
        super().close()

    def analyze(self, folder, expected):
        self.previous = self.response = None
        return super().analyze(folder, expected)

    def inspect(self, root, hashes):
        try:
            return self._inspect(root, hashes)
        except Exception:
            self.close()
            raise

    def _inspect(self, root, hashes):
        key = (root, hashes)
        if self.previous:
            prior, files = self.previous
            if prior != root or manifests(files) != manifests(hashes) or self.process.poll() is not None:
                self.close()
        if self.previous == key:
            self.count += 1
            result = {**self.response, "reused": True, "first": False, "request_ms": 0,
                      "parsed": 0, "rebuilt": []}
            if self.count >= self.lifetime:
                result["retired"] = "age"
                self.close()
            return result
        result = super()._request(root, None, hashes)
        result["reused"] = False
        if self.process is not None:
            self.previous, self.response = key, result
        return result


def manifests(files):
    return {name: sha for name, sha in files.items() if not name.endswith(".cs")}


def save(after, before, native, reply):
    code, report, directory = native
    graph = snapshot(after, before, report, reply, directory)
    status = "parcial" if graph["partial"] else "creado"
    summary = (f"# Análisis semántico .NET 10\n\n"
               f"- Informe nativo: [SUMMARY.md](SUMMARY.md) · salida {code}\n"
               f"- Errores del compilador: {len(reply['errors'])}\n"
               f"- Grafo {status}: [{GRAPH}]({GRAPH}) · {len(graph['edges'])} relaciones\n")
    summary += publish(directory, report["issues"], reply["diagnostics"])
    with (directory / SUMMARY).open("x", encoding="utf8") as output:
        output.write(summary)
    return summary, directory


def semantic_pass(session, root):
    before = inventory(root)
    reply = session.inspect(root, before)
    return before, reply, inventory(root)


def parallel(pool, session, root, incremental=False):
    semantic = pool.submit(semantic_pass, session, root)
    result = native_scan(root, incremental)
    before, reply, after = semantic.result()
    summary, directory = save(after, before, result, reply)
    return (result[0], fields(result[1])), reply, summary, directory


def analyze(root, command):
    with closing(GraphSession(command)) as session, ThreadPoolExecutor(max_workers=1) as pool:
        result, reply, summary, directory = parallel(pool, session, root)
        print(summary)
        print(f"Informe: {directory / SUMMARY}", file=sys.stderr)
        return result[0] or int(bool(reply["errors"]))


def bounded_scan(root, incremental):
    # End both Roslyn and the coordinator per request. Do not retain a
    # decoded native JSON report alongside the next request's compiler.
    with closing(GraphSession(worker_command())) as session:
        before = inventory(root)
        reply = session.inspect(root, before)
    native = native_scan(root, incremental, bounded=True)
    summary, directory = save(inventory(root), before, native, reply)
    print(summary)
    print(f"Informe: {directory / SUMMARY}", file=sys.stderr)
    return native[0] or int(bool(reply["errors"]))


def interactive(root, incremental):
    status = 0
    with closing(GraphSession(worker_command())) as session, ThreadPoolExecutor(max_workers=1) as pool:
        for line in sys.stdin:
            if line.strip() != "scan":
                raise ValueError("Se esperaba scan")
            result, reply, summary, directory = parallel(pool, session, root, incremental)
            status = result[0] or int(bool(reply["errors"]))
            print(summary)
            print(f"- Proyectos recompilados: {len(reply['rebuilt'])} · archivos procesados: {reply['parsed']}")
            print(f"- Salida: {status} · informe: {directory / SUMMARY}", flush=True)
    return status


def render(args):
    graph = json.loads(args.snapshot.read_bytes())
    if graph["schema"] != 1 or (args.root and inventory(args.root) != graph["inputs"]):
        raise ValueError("Instantánea incompatible o desactualizada")
    print(f"# Relaciones · {graph['run']}\n")
    if graph["partial"]:
        print("Cobertura semántica parcial.")
    if args.query == "impact":
        print("Impacto potencial, no ejecución confirmada.")
    for level, edge in query(graph, args.query, args.symbol, args.depth, args.limit):
        print(f"- {level} · {edge['kind']} · `{edge['source']}` → `{edge['target']}` "
              f"· `{edge['file']}:{edge['line']}`")


def main():
    parser = argparse.ArgumentParser(description="Análisis semántico local de .NET 10")
    sub = parser.add_subparsers(dest="action", required=True)
    scan = sub.add_parser("scan")
    scan.add_argument("root", type=Path)
    session = sub.add_parser("session")
    session.add_argument("root", type=Path)
    session.add_argument("--incremental", action="store_true", help="Usar caché privada del motor nativo")
    scan.add_argument("--bounded", action="store_true", help="Separar Roslyn y el motor nativo")
    scan.add_argument("--incremental", action="store_true", help="Reutilizar caché nativa con --bounded")
    graph = sub.add_parser("graph")
    graph.add_argument("query", choices=QUERIES)
    graph.add_argument("symbol")
    graph.add_argument("--snapshot", type=Path, required=True)
    graph.add_argument("--root", type=Path)
    graph.add_argument("--depth", type=int, default=3)
    graph.add_argument("--limit", type=int, default=50)
    args = parser.parse_args()
    if args.action == "graph":
        return render(args)
    if args.action == "session":
        return interactive(args.root.resolve(strict=True), args.incremental)
    return scan_command(args, parser)


def scan_command(args, parser):
    if args.bounded:
        return bounded_scan(args.root.resolve(strict=True), args.incremental)
    if args.incremental:
        parser.error("--incremental requiere --bounded en scan")
    return analyze(args.root.resolve(strict=True), worker_command())


def worker_command():
    config = Path(os.environ["SDK_DIR"]) / "Roslyn/bincore/csc.runtimeconfig.json"
    return [os.environ["DOTNET_BIN"], "exec", "--runtimeconfig", config,
               os.environ["WORKER_DLL"], os.environ["REF_DIR"], os.environ["ASP_REF_DIR"], "--graph"]


def one_shot(root, native):
    folder = Path(root)
    with closing(GraphSession(worker_command())) as session:
        before, reply, after = semantic_pass(session, folder)
    _, stderr = native.communicate(timeout=120)
    result = read_report(folder, native.returncode, stderr)
    summary, directory = save(after, before, result, reply)
    print(summary)
    print(f"Informe: {directory / SUMMARY}", file=sys.stderr)
    return result[0] or int(bool(reply["errors"]))



if __name__ == "__main__":
    try:
        sys.exit(main())
    except (KeyError, ValueError, OSError, RuntimeError, MemoryError) as error:
        sys.exit(f"Análisis incompleto: {error}")
