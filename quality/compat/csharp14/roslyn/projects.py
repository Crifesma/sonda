"""Read only the explicit, trusted .NET 10 fixture subset. Never invoke MSBuild."""
from graphlib import TopologicalSorter
from xml.etree import ElementTree


def require(condition):
    if not condition:
        raise ValueError("Unsupported or inconsistent .NET 10 fixture")


def read_xml(path):
    require(not path.is_symlink())
    text = path.read_text(encoding="utf-8-sig")
    require("<!" not in text)
    return ElementTree.fromstring(text)


def leaf(node, tag, attribute):
    require(node.tag == tag and set(node.attrib) == {attribute} and not len(node))
    return node.attrib[attribute].replace("\\", "/")


def project_path(node):
    path = leaf(node, "Project", "Path")
    name = path.split("/")[0]
    require(name.isascii() and name.isalnum() and path == f"{name}/{name}.csproj")
    return name


def project_items(project):
    for group in project:
        require(not group.attrib)
        if group.tag == "PropertyGroup":
            require(len(group) == 1 and group[0].tag == "TargetFramework"
                    and not group[0].attrib and not len(group[0]) and group[0].text == "net10.0")
        else:
            require(group.tag == "ItemGroup")
            yield from group


def dependencies(project, names):
    references = []
    framework = False
    for item in project_items(project):
        if item.tag == "FrameworkReference":
            require(not framework and leaf(item, item.tag, "Include") == "Microsoft.AspNetCore.App")
            framework = True
        else:
            path = leaf(item, "ProjectReference", "Include")
            name = path.split("/")[-1].removesuffix(".csproj")
            require(name in names and path == f"../{name}/{name}.csproj" and name not in references)
            references.append(name)
    return references, framework


def read_project(folder, names):
    require(not folder.is_symlink() and not any(p.is_symlink() or p.is_dir()
                                               for p in folder.iterdir()))
    project = read_xml(folder / f"{folder.name}.csproj")
    require(project.tag == "Project" and project.attrib == {"Sdk": "Microsoft.NET.Sdk"})
    require(len(project.findall("PropertyGroup")) == 1)
    references, framework = dependencies(project, names)
    files = sorted(str(path) for path in folder.glob("*.cs"))
    require(files)
    return {"Name": folder.name, "Files": files, "References": references, "Framework": framework}


def has_solution(folder):
    return any(folder.glob("*.slnx"))


def solution(folder):
    manifest, = folder.glob("*.slnx")
    root = read_xml(manifest)
    require(root.tag == "Solution" and not root.attrib and not folder.is_symlink())
    names = [project_path(item) for item in root]
    require(names and len(set(names)) == len(names))
    require({p.name for p in folder.iterdir() if p.is_dir()} == set(names))
    require(not list(folder.glob("*.cs")))
    projects = {name: read_project(folder / name, names) for name in names}
    graph = {key: project["References"] for key, project in projects.items()}
    return [projects[name] for name in TopologicalSorter(graph).static_order()]


def sources(folder):
    if has_solution(folder):
        return sorted(folder.glob("*/*.cs"))
    return sorted(folder.glob("*.cs"))
