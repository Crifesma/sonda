"""Immutable, source-bound semantic snapshots for the optional .NET experiment."""
import hashlib
import json
from collections import defaultdict, deque

from projects import sources

GRAPH = "semantic-graph.json"
QUERIES = ("consumers", "dependencies", "implementations", "impact")


def inventory(root):
    files = sources(root) + sorted(root.glob("*.slnx")) + sorted(root.glob("*/*.csproj"))
    return {p.relative_to(root).as_posix(): hashlib.sha256(p.read_bytes()).hexdigest()
            for p in files}


def snapshot(after, before, native, reply, directory):
    actual = {item["path"]: item["sha256"] for item in native["files"]}
    expected = {name: sha for name, sha in before.items() if name.endswith(".cs")}
    if before != after or actual != expected:
        raise ValueError("El proyecto cambió durante el análisis")
    edges = sorted(reply["edges"], key=edge_key)
    if any(edge["file"] not in before or edge["line"] < 1 for edge in edges):
        raise ValueError("Relación sin ubicación válida")
    data = {"schema": 1, "run": directory.name, "inputs": before, "edges": edges,
            "partial": bool(reply["errors"] or native["warnings"])}
    with (directory / GRAPH).open("x", encoding="utf8") as output:
        json.dump(data, output, ensure_ascii=False)
    return data


def edge_key(edge):
    return tuple(edge[key] for key in ("source", "target", "kind", "file", "line"))


def resolve(symbols, name):
    if name in symbols:
        return name
    matches = sorted(s for s in symbols if s.split("(")[0].split(".")[-1].split(":")[-1] == name)
    if len(matches) != 1:
        raise ValueError("Símbolo desconocido o ambiguo: " + ", ".join(matches[:10]))
    return matches[0]


def index_edges(edges, mode):
    links = defaultdict(list)
    for edge in edges:
        kind = edge["kind"]
        source, target = edge["source"], edge["target"]
        if mode == "dependencies":
            links[source].append((target, edge))
        elif mode == "impact":
            links[target].append((source, edge))
            if kind == "registers":
                links[source].append((target, edge))
        elif (mode == "implementations" and kind == "implements") or (
                mode == "consumers" and kind not in ("contains", "implements", "registers")):
            links[target].append((source, edge))
    return links


def query(graph, mode, name, depth=3, limit=50):
    if mode not in QUERIES or not 1 <= depth <= 8 or not 1 <= limit <= 200:
        raise ValueError("Consulta fuera de límites")
    symbols = {e[key] for e in graph["edges"] for key in ("source", "target")}
    start = resolve(symbols, name)
    links = index_edges(graph["edges"], mode)
    queue = deque([(start, 0)])
    visited = {start}
    distinct = set()
    for level, edge in walk(links, queue, visited, depth if mode == "impact" else 1):
        key = edge_key(edge)
        if key not in distinct:
            distinct.add(key)
            yield level, edge
            if len(distinct) >= limit:
                break


def walk(links, queue, visited, depth):
    while queue:
        symbol, level = queue.popleft()
        for other, edge in links[symbol]:
            yield level + 1, edge
            if other not in visited and level + 1 < depth:
                visited.add(other)
                queue.append((other, level + 1))
