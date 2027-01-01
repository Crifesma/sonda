"""Offline CLI integration checks. Run against an installed preview, never a target checkout."""
import json
import os
from pathlib import Path
import subprocess
import tempfile

GRAPH_FILE = "graph.sqlite"


def scan(root, *packs, flags=()):
    args = [os.environ["QUALITY_BIN"], "scan", root, *flags]
    for pack in packs:
        args.extend(["--pack", pack])
    proc = subprocess.run(args, capture_output=True, text=True, check=False)
    assert proc.returncode in (0, 1, 3), proc.stderr[:200]
    folder = Path(proc.stderr.split("Informe: ")[-1].strip()).parent
    return folder, json.loads((folder / "result.json").read_bytes())


def baseline(root):
    for suffix in ("js", "jsx", "ts", "tsx"):
        (root / f"bad.{suffix}").write_text("export function demo(x) { debugger; return x === x; }")
        (root / f"good.{suffix}").write_text("export function demo(x) { return x === 1; }")
    for suffix in ("css", "scss"):
        (root / f"bad.{suffix}").write_text("a { color: #12345; }")
        (root / f"good.{suffix}").write_text("a { color: #abcdef; }")
    invalid_image = root / "bad.html"
    invalid_image.write_text('<img src="icon.svg">')
    (root / "good.html").write_text('<img src="icon.svg" alt="">')
    (root / "node_modules").mkdir()
    (root / "node_modules/ignored.html").write_text("<img>")
    (root / "link.html").symlink_to(invalid_image)
    folder, report = scan(root, "web")
    native = {(i["path"], i["rule"]) for i in report["issues"]}
    for suffix in ("js", "jsx", "ts", "tsx"):
        for rule in ("js/no-debugger", "js/self-compare"):
            assert (f"bad.{suffix}", rule) in native
            assert (f"good.{suffix}", rule) not in native
    review = report["quality"]["web"]
    assert [f["path"] for f in review["findings"]] == ["bad.css", invalid_image.name, "bad.scss"]
    assert len(review["files"]) == 10
    assert "web/img-alt" in (folder / "SUMMARY.md").read_text()
    assert "web" not in scan(root)[1]["quality"]


def typescript(root):
    (root / "View.tsx").write_text('const n: number = "x"; function View(props) { props.x = n; return <b/>; }')
    for pack in ("web", "react", "web"):
        results = scan(root, pack)[1]["quality"]["web"]["findings"]
        rules = {item["rule"] for item in results}
        assert "typescript/primitive-initializer" in rules
        assert ("react/props-mutation" in rules) == (pack == "react")


def imported_constant(root):
    provider = root / "price.ts"
    (root / "view.ts").write_text("import { amount as fee } from './price'; const x = fee as number;")
    provider.write_text("export const amount: number = 42;")
    def review():
        return scan(root, "web")[1]["quality"]["web"]
    assert [f["rule"] for f in review()["findings"]] == ["typescript/redundant-assertion"]
    assert review()["reused"] == 2
    provider.write_text("export const amount: string = '42';")
    changed = review()
    assert changed["reused"] == 1 and not changed["findings"]
    provider.unlink()
    assert not review()["findings"]


def barrel(root):
    provider = root / "provider.ts"
    bridge = root / "index.ts"
    provider.write_text("export const value: number = 5;")
    bridge.write_text("export {value as remote} from './provider';")
    (root / "use.ts").write_text("import {remote as x} from './index'; const y=x as number;")

    def review():
        return scan(root, "web")[1]["quality"]["web"]

    assert len(review()["findings"]) == 1
    provider.write_text("export const value: string = '5';")
    changed = review()
    assert changed["reused"] == 2 and not changed["findings"]
    provider.write_text("export const value: number = 5;")
    assert len(review()["findings"]) == 1
    for source in ("export {remote} from './index';",
                   "export type {value as remote} from './provider';",
                   "export {value as remote} from 'external';"):
        bridge.write_text(source)
        assert not review()["findings"]


def react(root):
    component = root / "Widget.tsx"
    component.write_text("import {useState} from 'react';\n"
                         "function Widget(props) { if (props.ready) useState(0); "
                         "props.title = 'X'; return <b>{props.title}</b>; }")
    _, report = scan(root, "react")
    assert {f["rule"] for f in report["quality"]["web"]["findings"]} == {
        "react/hook-order", "react/props-mutation"}
    component.write_text("export function Widget(props) { return <b>{props.title}</b>; }")
    assert not scan(root, "react")[1]["quality"]["web"]["findings"]


def vue(root):
    component = root / "Gallery.vue"
    component.write_text('<template><i v-for="a in list" v-html="a"/></template>\n'
                         '<script setup>defineProps(); defineProps();</script>\n'
                         '<style scoped>.a >>> b {color:red}</style>')
    _, report = scan(root, "vue")
    assert {f["rule"] for f in report["quality"]["web"]["findings"]} == {
        "vue/template-v-for-key", "vue/template-v-html", "vue/composition-duplicate-macro",
        "vue/style-legacy-deep-selector"}
    component.write_text('<template><i v-for="a in list" :key="a.id">{{a}}</i></template>\n'
                         '<script>export default {data(){return {list:[]}}}</script>')
    assert not scan(root, "vue")[1]["quality"]["web"]["findings"]


def api_graph(root):
    import sqlite3

    client = root / "client.ts"
    server = root / "Program.cs"
    client.write_text("fetch('/api/check?q=private');\naxios.post('/api/send', payload);\n"
                      "fetch('/api/check', {...config});\naxios.get('/api/check', {baseURL: host});")
    server.write_text('app.MapGet("/api/check", () => 1);\napp.MapPost("/api/send", () => 1);')
    folder, _ = scan(root, "react", flags=("--graph",))
    db = sqlite3.connect((folder / GRAPH_FILE).as_uri() + "?mode=ro", uri=True)
    rows = db.execute("SELECT src_path,dst_path,symbol FROM edges WHERE kind='calls_api' ORDER BY symbol").fetchall()
    db.close()
    assert rows == [(client.name, server.name, "api_get"), (client.name, server.name, "api_post")]
    assert b"q=private" not in (folder / GRAPH_FILE).read_bytes()
    proc = subprocess.run([os.environ["QUALITY_BIN"], "graph", "--analysis", folder.name,
                           server.name, "--incoming"], check=True, capture_output=True, text=True)
    assert "calls_api" in proc.stdout

def graph_bindings(root):
    import sqlite3
    from contextlib import closing

    component = root / "View.tsx"
    source = ("import {Card} from './card'; const price=1; "
              "function get(){return price} const View=()=> <Card price={get()}/>;")
    (root / "card.ts").write_text("export const Card=1;")
    component.write_text(source)
    for text, hits in ((source, 0), (source, 2), (source.replace("get()", "fetchValue()"), 1)):
        component.write_text(text)
        folder, _ = scan(root, "react", flags=("--graph",))
        with closing(sqlite3.connect((folder / GRAPH_FILE).as_uri() + "?mode=ro", uri=True)) as db:
            if not db.execute("SELECT 1 FROM sqlite_master WHERE name='web_analysis'").fetchone():
                assert not os.environ.get("EXPECT_OXC")
                return
            assert db.execute("SELECT SUM(reused) FROM web_analysis").fetchone() == (hits,)
            rows = db.execute(
                "SELECT caller.name,r.role,t.name FROM web_refs r "
                "JOIN web_bindings t ON t.path=r.path AND t.id=r.target "
                "JOIN web_bindings caller ON caller.path=r.path AND caller.id=r.owner"
            ).fetchall()
            name = "fetchValue" if hits == 1 else "get"
            assert sorted(rows) == sorted([(name, "read", "price"), ("View", "component", "Card"),
                                           ("View", "call", name)])


def incremental(root):
    path = root / "Colors.scss"
    path.write_text("a{color:#12345;}")
    page = root / "Card.html"
    page.write_text("<img>")
    packs = ("react", "vue")

    def review():
        return scan(root, *packs)[1]["quality"]["web"]

    first = review()
    assert len(first["findings"]) == 2
    assert review()["reused"] == 2
    path.write_text("a{color:#abcdef;}")
    edited = review()
    assert edited["reused"] == 1
    assert [finding["path"] for finding in edited["findings"]] == [page.name]
    page.unlink()
    assert not review()["findings"]
    path.rename(root / "renamed.css")
    assert review()["reused"] == 0


def intersection_cache(root):
    path = root / "types.ts"
    source = "type Combined<T> = T & unknown;"
    path.write_text(source)
    rule = "ts/redundant-union-constituent"
    for text, reused, expected in (
        (source, 0, [rule]), (source, 1, [rule]),
        ("type Combined<T> = T & { id: number };", 0, []), (source, 1, [rule])
    ):
        path.write_text(text)
        folder, result = scan(root, "web")
        web = result["quality"]["web"]
        assert web["reused"] == reused
        assert [item["rule"] for item in web["findings"]] == expected
        assert (rule in (folder / "SUMMARY.md").read_text()) == bool(expected)


def linked_cache(root):
    provider = root / "price.ts"
    bridge = root / "index.ts"
    source = "export function price(){return 42;}"
    provider.write_text(source)
    bridge.write_text("export {price as rate} from './price';")
    (root / "consumer.ts").write_text(
        "import {rate as read} from './index';\n"
        "const a=read() as number;\nconst b=read()!;\nconst c=read() as string;")

    def verify(reused, *lines):
        review = scan(root, "web")[1]["quality"]["web"]
        assert review["reused"] == reused, review["reused"]
        assert sorted(f["line"] for f in review["findings"]) == sorted(lines), review["findings"]

    verify(0, 2, 3)
    verify(3, 2, 3)
    provider.write_text("export function price(){return 'value';}")
    verify(2, 3, 4)
    provider.write_text("export function price():number|null{return 42;}")
    verify(2)
    config = root / "tsconfig.json"
    config.write_text('{"compilerOptions":{"strict":false}}')
    verify(3, 3)
    provider.write_text(source)
    verify(3, 2, 3)
    config.unlink()
    provider.unlink()
    verify(2)
    provider.write_text(source)
    verify(3, 2, 3)
    bridge.write_text("export {rate} from './index';")
    verify(2)


def semantic_cache(root):
    component = root / "Widget.tsx"
    model = root / "model.ts"
    hook = ("import {useState} from 'react';\n"
            "import {renderHook as run} from '@testing-library/react';\n"
            "run(() => useState(0));")
    generic = "interface Box<T>{data:T}\nfunction read(box:Box<number>){return box.data!}"
    assertion = "typescript/redundant-assertion"

    def expect(reused, *rules):
        report = scan(root, "react")[1]["quality"]["web"]
        assert report["reused"] == reused, report["reused"]
        actual = sorted(item["rule"] for item in report["findings"])
        assert actual == sorted(rules), actual

    component.write_text(hook)
    model.write_text(generic)
    expect(0, assertion)
    expect(2, assertion)
    component.write_text(hook.replace("@testing-library/react", "local-test"))
    expect(1, assertion, "react/hook-context")
    model.write_text(generic.replace("number", "number|null"))
    expect(1, "react/hook-context")
    component.write_text(hook)
    expect(2)
    model.write_text(generic)
    expect(2, assertion)


def null_config(root):
    child = root / "app"
    child.mkdir()
    (child / "test.ts").write_text("function f(x: string | null) { return x! + x!; }")
    config = root / "tsconfig.json"

    def review(count):
        report = scan(root, "web")[1]["quality"]["web"]
        assert len(report["findings"]) == count
        return report["reused"]

    review(0)
    config.write_text('{"compilerOptions":{"strictNullChecks":false}}')
    assert review(2) == 1
    config.write_text('{/* project */ "compilerOptions":{"strictNullChecks":false,},}')
    assert review(2) == 1
    nested = child / config.name
    nested.write_text("{}")
    review(0)
    base = root / "base.json"
    base.write_text('{"compilerOptions":{"strictNullChecks":false}}')
    nested.write_text('{"extends":"../base.json","compilerOptions":{"strict":true}}')
    assert review(2) == 1
    base.write_text('{"compilerOptions":{"strictNullChecks":true}}')
    review(0)
    base.write_text('{"extends":"./base.json","compilerOptions":{"strict":false}}')
    review(0)
    nested.write_text('{"compilerOptions":{"strict":false}}')
    review(2)
    nested.unlink()
    config.write_text('{"compilerOptions":{"strictNullChecks":true}}')
    review(0)
    config.write_text('{"extends":"./base","compilerOptions":{"strictNullChecks":false}}')
    review(0)


if __name__ == "__main__":
    for test in (baseline, barrel, imported_constant, typescript, react, vue, api_graph, incremental, null_config, semantic_cache, linked_cache, intersection_cache, graph_bindings):
        with tempfile.TemporaryDirectory() as work:
            test(Path(work))
