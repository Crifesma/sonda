//! Strict, read-only loading of the small trusted .NET solution subset used by M3d.
//! This module parses manifests as data only; it never invokes MSBuild or executes code.
use anyhow::{Context, Result, anyhow, ensure};
use roxmltree::{Document, Node};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Load the trusted solution subset and return projects in graphlib-compatible order,
/// together with a source-bound inventory of the relevant files.
pub(crate) fn load(root: &Path) -> Result<(serde_json::Value, BTreeMap<String, String>)> {
    let root = trusted_root(root)?;
    let mut manifests = matching_files(&root, "slnx", false)?;
    manifests.extend(matching_files(&root, "sln", false)?);
    ensure!(
        manifests.len() == 1,
        "Se requiere exactamente una solución .sln o .slnx"
    );
    let solution_path = &manifests[0];
    let (text, manifest_hash) = read_xml(solution_path)?;
    let paths = declared(solution_path, &text)?;
    let mut folders = BTreeMap::new();
    let mut names = Vec::new();
    for path in paths {
        let folder = project_folder(&path)?;
        let name = file_name(&folder)?;
        ensure!(
            folders.insert(name.clone(), folder).is_none(),
            "Proyecto duplicado"
        );
        names.push(name);
    }
    ensure!(!names.is_empty(), "La solución no contiene proyectos");
    validate_layout(&root, &folders)?;
    let mut projects = HashMap::new();
    let mut source_hashes = BTreeMap::from([(file_name(solution_path)?, manifest_hash)]);
    for name in &names {
        let mut project = read_project(&root, &folders[name], &folders)?;
        source_hashes.append(&mut project.source_hashes);
        projects.insert(name.clone(), project);
    }

    let order = topological_order(&names, &projects)?;
    let ordered = order
        .into_iter()
        .map(|name| projects.remove(&name).expect("ordered project exists").json)
        .collect::<Vec<_>>();
    Ok((serde_json::Value::Array(ordered), source_hashes))
}

pub(crate) fn has_classic(root: &Path) -> Result<bool> {
    has_manifest(root, false)
}

pub(crate) fn has_solution(root: &Path) -> Result<bool> {
    has_manifest(root, true)
}

fn has_manifest(root: &Path, include_xml: bool) -> Result<bool> {
    for entry in fs::read_dir(root)? {
        if entry?.path().extension().is_some_and(|ext| {
            (include_xml && ext.eq_ignore_ascii_case("slnx")) || ext.eq_ignore_ascii_case("sln")
        }) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Recompute the exact inventory used by the semantic experiment.
pub(crate) fn inventory(root: &Path) -> Result<BTreeMap<String, String>> {
    let root = trusted_root(root)?;
    if has_solution(&root)? {
        return load(&root).map(|(_, snapshot)| snapshot);
    }
    flat_inventory(&root)
}

struct Project {
    references: Vec<String>,
    json: serde_json::Value,
    source_hashes: BTreeMap<String, String>,
}

fn trusted_root(root: &Path) -> Result<PathBuf> {
    let metadata =
        fs::symlink_metadata(root).context("No se pudo inspeccionar la raíz del proyecto")?;
    ensure!(
        metadata.is_dir() && !metadata.file_type().is_symlink(),
        "La raíz del proyecto debe ser un directorio real"
    );
    root.canonicalize()
        .context("No se pudo resolver la raíz del proyecto")
}

fn project_sources(folder: &Path, manifest: &Path) -> Result<Vec<PathBuf>> {
    let mut pending = vec![folder.to_owned()];
    let mut sources = Vec::new();
    let mut found = false;
    while let Some(dir) = pending.pop() {
        for item in fs::read_dir(dir)? {
            let item = item?;
            let kind = item.file_type()?;
            let path = item.path();
            let name = file_name(&path)?;
            ensure!(!name.contains('\\'), "Ruta ambigua en el proyecto");
            if kind.is_dir() {
                ensure!(
                    !matches!(name.to_ascii_lowercase().as_str(), "bin" | "obj" | ".git"),
                    "No se admiten directorios generados en la solución"
                );
                pending.push(path);
                continue;
            }
            ensure!(
                kind.is_file(),
                "No se permiten enlaces ni archivos especiales"
            );
            match path.extension().and_then(|x| x.to_str()) {
                Some("cs") => sources.push(path),
                Some("csproj") if path == manifest => found = true,
                Some(ext)
                    if matches!(
                        ext.to_ascii_lowercase().as_str(),
                        "csproj" | "cs" | "slnx" | "sln" | "props" | "targets"
                    ) =>
                {
                    anyhow::bail!("Entrada de compilación no compatible")
                }
                _ => (),
            }
        }
    }
    ensure!(found, "Falta el manifiesto de proyecto");
    Ok(sources)
}

pub(crate) fn declared(path: &Path, text: &str) -> Result<Vec<String>> {
    if path.extension().is_some_and(|ext| ext == "sln") {
        return crate::classic::paths(text);
    }
    let document = parse_xml(text)?;
    let solution = document.root_element();
    require_tag(solution, "Solution")?;
    ensure!(
        solution.attributes().len() == 0,
        "Manifiesto de solución no compatible"
    );
    let mut paths = Vec::new();
    for item in element_children(solution) {
        if tag_is(item, "Folder") {
            ensure!(
                item.attributes().len() == 1 && item.attribute("Name").is_some(),
                "Carpeta no compatible"
            );
            for nested in element_children(item) {
                paths.push(leaf(nested, "Project", "Path")?);
            }
        } else {
            paths.push(leaf(item, "Project", "Path")?);
        }
    }
    Ok(paths)
}

fn project_folder(path: &str) -> Result<PathBuf> {
    let dir = Path::new(path)
        .parent()
        .context("Proyecto sin directorio")?;
    let name = file_name(dir)?;
    let prefix = dir.parent().context("Carpeta no válida")?;
    ensure!(
        matches!(prefix.to_str(), Some("" | "src" | "tests"))
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            && !name.starts_with('.')
            && path == format!("{}/{name}.csproj", relative_to_slash(dir)),
        "Ruta de proyecto incompatible"
    );
    Ok(dir.to_owned())
}

fn validate_layout(root: &Path, folders: &BTreeMap<String, PathBuf>) -> Result<()> {
    let expected: HashSet<_> = folders.values().map(|p| root.join(p)).collect();
    let mut actual = HashSet::new();
    let mut pending = vec![root.to_owned()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let kind = entry.file_type()?;
            ensure!(!kind.is_symlink(), "No se permiten enlaces en la solución");
            if kind.is_dir() {
                if expected.contains(&path) {
                    actual.insert(path);
                } else if matches!(file_name(&path)?.as_str(), "src" | "tests")
                    && path.parent() == Some(root)
                {
                    pending.push(path);
                } else {
                    ensure!(path == root.join(".git"), "Directorio ajeno a la solución");
                }
            } else {
                ensure!(
                    !matches!(
                        path.extension().and_then(|e| e.to_str()),
                        Some("cs" | "csproj" | "props" | "targets")
                    ),
                    "Entradas de compilación externas a los proyectos"
                );
            }
        }
    }
    ensure!(expected == actual, "Inventario de proyectos incompleto");
    Ok(())
}

fn read_project(
    root: &Path,
    relative_folder: &Path,
    folders: &BTreeMap<String, PathBuf>,
) -> Result<Project> {
    let folder = &root.join(relative_folder);
    let metadata = fs::symlink_metadata(folder).context("No se pudo inspeccionar el proyecto")?;
    ensure!(
        metadata.is_dir() && !metadata.file_type().is_symlink(),
        "Directorio de proyecto no válido"
    );

    let expected_name = file_name(folder)?;
    let expected_manifest = folder.join(format!("{expected_name}.csproj"));
    let source_paths = project_sources(folder, &expected_manifest)?;
    ensure!(
        !source_paths.is_empty(),
        "El proyecto no contiene archivos C#"
    );

    let (xml, manifest_hash) = read_xml(&expected_manifest)?;
    let document = parse_xml(&xml)?;
    let project = document.root_element();
    require_tag(project, "Project")?;
    ensure!(
        project.attributes().len() == 1 && project.attribute("Sdk") == Some("Microsoft.NET.Sdk"),
        "Manifiesto de proyecto no compatible"
    );

    let groups = element_children(project);
    ensure!(
        groups
            .iter()
            .filter(|node| node.tag_name().name() == "PropertyGroup"
                && node.tag_name().namespace().is_none())
            .count()
            == 1,
        "El proyecto debe declarar exactamente un PropertyGroup"
    );

    let (references, framework) = dependencies(project, relative_folder, folders)?;
    let mut file_hashes = source_paths
        .into_iter()
        .map(|path| {
            let bytes = fs::read(&path).context("No se pudo leer un archivo C# del proyecto")?;
            Ok((
                path.to_string_lossy().into_owned(),
                crate::graph::hex_digest(&bytes),
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    file_hashes.sort_by(|left, right| left.0.cmp(&right.0));
    let files = file_hashes
        .iter()
        .map(|(path, _)| path.clone())
        .collect::<Vec<_>>();
    let hashes = file_hashes
        .iter()
        .map(|(_, hash)| hash.clone())
        .collect::<Vec<_>>();
    let mut source_hashes = file_hashes
        .iter()
        .map(|(path, hash)| {
            let relative = Path::new(path)
                .strip_prefix(root)
                .expect("source is within project root");
            (relative_to_slash(relative), hash.clone())
        })
        .collect::<BTreeMap<_, _>>();

    source_hashes.insert(
        relative_to_slash(&relative_folder.join(format!("{expected_name}.csproj"))),
        manifest_hash,
    );
    let json = serde_json::json!({
        "Name": expected_name,
        "Folder": folder,
        "Files": files,
        "References": references.clone(),
        "Framework": framework,
        "Hashes": hashes,
    });
    Ok(Project {
        references,
        json,
        source_hashes,
    })
}

fn resolve_reference(
    folder: &Path,
    path: &str,
    folders: &BTreeMap<String, PathBuf>,
) -> Result<String> {
    let mut target = folder.to_owned();
    for part in path.split('/') {
        match part {
            ".." => ensure!(target.pop(), "Referencia fuera de la solución"),
            "." => (),
            "" => anyhow::bail!("Referencia vacía o absoluta"),
            _ => target.push(part),
        }
    }
    let expected = project_folder(&relative_to_slash(&target))?;
    let name = file_name(&expected)?;
    ensure!(
        folders.get(&name) == Some(&expected),
        "Proyecto no declarado en la solución"
    );
    Ok(name)
}

fn dependencies(
    project: Node<'_, '_>,
    folder: &Path,
    folders: &BTreeMap<String, PathBuf>,
) -> Result<(Vec<String>, bool)> {
    let mut references = Vec::new();
    let mut framework = false;
    for group in element_children(project) {
        ensure!(
            group.attributes().len() == 0,
            "Grupo de proyecto no compatible"
        );
        if tag_is(group, "PropertyGroup") {
            let items = element_children(group);
            ensure!(
                items.len() == 1
                    && tag_is(items[0], "TargetFramework")
                    && items[0].attributes().len() == 0
                    && element_children(items[0]).is_empty()
                    && items[0].text() == Some("net10.0"),
                "El proyecto debe apuntar únicamente a net10.0"
            );
        } else {
            ensure!(
                tag_is(group, "ItemGroup"),
                "Grupo de proyecto no compatible"
            );
            for item in element_children(group) {
                if tag_is(item, "FrameworkReference") {
                    ensure!(
                        !framework
                            && leaf(item, "FrameworkReference", "Include")?
                                == "Microsoft.AspNetCore.App",
                        "FrameworkReference no compatible o duplicada"
                    );
                    framework = true;
                } else {
                    let path = leaf(item, "ProjectReference", "Include")?;
                    let name = resolve_reference(folder, &path, folders)?;
                    ensure!(
                        !references.contains(&name),
                        "Referencia de proyecto duplicada"
                    );
                    references.push(name);
                }
            }
        }
    }
    Ok((references, framework))
}

fn topological_order(names: &[String], projects: &HashMap<String, Project>) -> Result<Vec<String>> {
    // graphlib's static_order emits each ready batch in graph insertion order, then
    // releases dependents in the order their predecessor nodes are completed.
    let mut remaining = HashMap::<String, usize>::new();
    let mut successors = HashMap::<String, Vec<String>>::new();
    for name in names {
        let references = &projects.get(name).expect("project was loaded").references;
        remaining.insert(name.clone(), references.len());
        for reference in references {
            successors
                .entry(reference.clone())
                .or_default()
                .push(name.clone());
        }
    }
    let mut ready = names
        .iter()
        .filter(|name| remaining.get(*name) == Some(&0))
        .cloned()
        .collect::<Vec<_>>();
    let mut result = Vec::with_capacity(names.len());
    while !ready.is_empty() {
        let batch = std::mem::take(&mut ready);
        result.extend(batch.iter().cloned());
        for dependent in batch
            .iter()
            .flat_map(|name| successors.get(name).into_iter().flatten())
        {
            let count = remaining
                .get_mut(dependent)
                .context("Referencia desconocida")?;
            *count -= 1;
            if *count == 0 {
                ready.push(dependent.clone());
            }
        }
    }
    ensure!(
        result.len() == names.len(),
        "La solución contiene dependencias circulares"
    );
    Ok(result)
}

fn read_xml(path: &Path) -> Result<(String, String)> {
    let bytes = fs::read(path).context("No se pudo leer un manifiesto XML")?;
    let digest = crate::graph::hex_digest(&bytes);
    let mut text = String::from_utf8(bytes).context("El manifiesto no está codificado en UTF-8")?;
    if let Some(without_bom) = text.strip_prefix('\u{feff}') {
        text = without_bom.to_owned();
    }
    ensure!(
        !text.contains("<!"),
        "El manifiesto XML contiene construcciones no permitidas"
    );
    Ok((text, digest))
}

fn parse_xml(text: &str) -> Result<Document<'_>> {
    Document::parse(text).map_err(|_| anyhow!("Manifiesto XML no válido o no compatible"))
}

fn leaf(node: Node<'_, '_>, expected_tag: &str, attribute: &str) -> Result<String> {
    ensure!(
        tag_is(node, expected_tag)
            && node.attributes().len() == 1
            && node.attribute(attribute).is_some()
            && element_children(node).is_empty(),
        "Elemento de manifiesto no compatible"
    );
    Ok(node
        .attribute(attribute)
        .expect("validated attribute")
        .replace('\\', "/"))
}

fn require_tag(node: Node<'_, '_>, expected: &str) -> Result<()> {
    ensure!(
        tag_is(node, expected),
        "Elemento raíz de manifiesto no compatible"
    );
    Ok(())
}

fn tag_is(node: Node<'_, '_>, expected: &str) -> bool {
    node.is_element() && node.tag_name().namespace().is_none() && node.tag_name().name() == expected
}

fn element_children<'a, 'b>(node: Node<'a, 'b>) -> Vec<Node<'a, 'b>> {
    node.children().filter(Node::is_element).collect()
}

fn matching_files(
    folder: &Path,
    extension: &str,
    immediate_children: bool,
) -> Result<Vec<PathBuf>> {
    let mut matches = Vec::new();
    for entry in fs::read_dir(folder)
        .context("No se pudo enumerar el directorio del proyecto")?
        .collect::<std::io::Result<Vec<_>>>()
        .context("No se pudo enumerar el directorio del proyecto")?
    {
        let path = entry.path();
        let metadata =
            fs::symlink_metadata(&path).context("No se pudo inspeccionar una entrada")?;
        ensure!(
            !metadata.file_type().is_symlink(),
            "No se permiten enlaces simbólicos en el proyecto"
        );
        if !immediate_children
            && metadata.is_file()
            && path.extension().is_some_and(|value| value == extension)
        {
            matches.push(path);
        } else if immediate_children && metadata.is_dir() {
            for child in fs::read_dir(&path)
                .context("No se pudo enumerar el directorio de proyecto")?
                .collect::<std::io::Result<Vec<_>>>()
                .context("No se pudo enumerar el directorio de proyecto")?
            {
                let child_path = child.path();
                let child_metadata = fs::symlink_metadata(&child_path)
                    .context("No se pudo inspeccionar una entrada de proyecto")?;
                ensure!(
                    !child_metadata.file_type().is_symlink(),
                    "No se permiten enlaces simbólicos en el proyecto"
                );
                if child_metadata.is_file()
                    && child_path
                        .extension()
                        .is_some_and(|value| value == extension)
                {
                    matches.push(child_path);
                }
            }
        }
    }
    matches.sort();
    Ok(matches)
}

fn flat_inventory(root: &Path) -> Result<BTreeMap<String, String>> {
    let mut files = matching_files(root, "cs", false)?;
    files.extend(matching_files(root, "csproj", true)?);
    files.sort();
    files.dedup();

    let mut inventory = BTreeMap::new();
    for path in files {
        let metadata = fs::symlink_metadata(&path).context("No se pudo inspeccionar un archivo")?;
        ensure!(
            metadata.is_file() && !metadata.file_type().is_symlink(),
            "El inventario contiene un archivo no válido"
        );
        let relative = path
            .strip_prefix(root)
            .context("El archivo del inventario está fuera del proyecto")?;
        let key = relative_to_slash(relative);
        let hash = crate::graph::hex_digest(&fs::read(&path)?);
        ensure!(
            inventory.insert(key, hash).is_none(),
            "Archivo duplicado en el inventario"
        );
    }
    Ok(inventory)
}

fn relative_to_slash(path: &Path) -> String {
    path.components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

fn file_name(path: &Path) -> Result<String> {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(str::to_owned)
        .ok_or_else(|| anyhow!("Nombre de proyecto no válido"))
}

#[cfg(test)]
mod tests {
    use super::{inventory, load};
    use std::fs;

    fn make_project(root: &std::path::Path, name: &str, references: &[&str], source: &str) {
        let folder = root.join(name);
        fs::create_dir(&folder).unwrap();
        let references = references
            .iter()
            .map(|reference| {
                format!("<ProjectReference Include=\"../{reference}/{reference}.csproj\" />")
            })
            .collect::<String>();
        fs::write(
            folder.join(format!("{name}.csproj")),
            format!("<Project Sdk=\"Microsoft.NET.Sdk\"><PropertyGroup><TargetFramework>net10.0</TargetFramework></PropertyGroup><ItemGroup>{references}</ItemGroup></Project>"),
        )
        .unwrap();
        fs::write(folder.join(format!("{name}.cs")), source).unwrap();
    }

    #[test]
    fn classic_and_xml_keep_solution_relative_project_identity() {
        let work = tempfile::tempdir().unwrap();
        let root = work.path();
        let src = root.join("src");
        let tests = root.join("tests");
        fs::create_dir(&src).unwrap();
        fs::create_dir(&tests).unwrap();
        make_project(&src, "Store.Core", &[], "class Item {}");
        make_project(&tests, "Store.Tests", &["Store.Core"], "class Check {}");
        let manifest = tests.join("Store.Tests/Store.Tests.csproj");
        let xml = fs::read_to_string(&manifest)
            .unwrap()
            .replace("../Store.Core/", r"..\..\src\Store.Core\");
        fs::write(&manifest, &xml).unwrap();
        let sln = root.join("Shop.sln");
        fs::write(&sln,concat!(
            "\u{feff}\r\nMicrosoft Visual Studio Solution File, Format Version 12.00\r\n",
            r#"Project("{2150E333-8FDC-42A3-9474-1A3956D46DE8}") = "src", "src", "{00000000-0000-0000-0000-000000000001}"
EndProject
Project("{9A19103F-16F7-4668-BE54-9A1E7A4F7556}") = "Store.Tests", "tests\Store.Tests\Store.Tests.csproj", "{00000000-0000-0000-0000-000000000002}"
EndProject
Project("{9A19103F-16F7-4668-BE54-9A1E7A4F7556}") = "Store.Core", "src\Store.Core\Store.Core.csproj", "{00000000-0000-0000-0000-000000000003}"
EndProject
Global
EndGlobal"#)).unwrap();
        let (classic, inputs) = load(root).unwrap();
        assert_eq!(classic[1]["References"][0], "Store.Core");
        assert!(inputs.contains_key("tests/Store.Tests/Store.Tests.cs"));
        fs::remove_file(sln).unwrap();
        fs::write(root.join("Shop.slnx"),r#"<Solution><Folder Name="/Libraries/"><Project Path="src/Store.Core/Store.Core.csproj"/><Project Path="tests/Store.Tests/Store.Tests.csproj"/></Folder></Solution>"#).unwrap();
        assert_eq!(classic, load(root).unwrap().0);
        fs::write(&manifest, xml.replace(r"..\..\src", r"..\..\..\src")).unwrap();
        assert!(load(root).is_err());
    }

    #[test]
    fn nested_sources_remain_distinct_and_fail_closed() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path();
        make_project(root, "App", &[], "class Entry{}");
        fs::write(
            root.join("App.slnx"),
            r#"<Solution><Project Path="App/App.csproj"/></Solution>"#,
        )
        .unwrap();
        for feature in ["Orders", "Quotes"] {
            let dir = root.join("App").join(feature);
            fs::create_dir(&dir).unwrap();
            fs::write(
                dir.join("Service.cs"),
                format!("namespace {feature}; class Service{{}}"),
            )
            .unwrap();
        }
        let (projects, snapshot) = load(root).unwrap();
        assert_eq!(projects[0]["Files"].as_array().unwrap().len(), 3);
        assert_ne!(
            snapshot["App/Orders/Service.cs"],
            snapshot["App/Quotes/Service.cs"]
        );
        fs::write(root.join("App/Orders/Service.cs"), "").unwrap();
        assert_ne!(snapshot, inventory(root).unwrap());
        fs::write(root.join("App/Orders/Other.csproj"), "").unwrap();
        assert!(load(root).is_err());
    }

    #[test]
    fn loads_projects_in_graphlib_order_and_hashes_all_inputs() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path();
        make_project(root, "B", &["A"], "class B {}\n");
        make_project(root, "C", &[], "class C {}\n");
        make_project(root, "A", &[], "class A {}\n");
        fs::write(
            root.join("Sample.slnx"),
            "<Solution><Project Path=\"B/B.csproj\"/><Project Path=\"C/C.csproj\"/><Project Path=\"A/A.csproj\"/></Solution>",
        )
        .unwrap();

        let (projects, before) = load(root).unwrap();
        let names = projects
            .as_array()
            .unwrap()
            .iter()
            .map(|project| project["Name"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(names, ["C", "A", "B"]);
        assert!(projects[0]["Files"][0].as_str().unwrap().starts_with('/'));
        assert_eq!(projects[2]["References"][0], "A");
        assert!(before.contains_key("Sample.slnx"));
        assert!(before.contains_key("A/A.csproj"));
        assert!(before.contains_key("B/B.cs"));
        assert_eq!(inventory(root).unwrap(), before);
    }

    #[test]
    fn rejects_duplicate_solution_manifests_and_cycles() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path();
        make_project(root, "A", &["B"], "class A {}\n");
        make_project(root, "B", &["A"], "class B {}\n");
        let solution =
            "<Solution><Project Path=\"A/A.csproj\"/><Project Path=\"B/B.csproj\"/></Solution>";
        fs::write(root.join("One.slnx"), solution).unwrap();
        assert!(load(root).is_err());
        fs::write(root.join("Two.slnx"), solution).unwrap();
        assert!(load(root).is_err());
    }

    #[test]
    fn rejects_manifest_declarations_and_unsupported_project_items() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path();
        make_project(root, "A", &[], "class A {}\n");
        fs::write(
            root.join("Sample.slnx"),
            "<!DOCTYPE Solution><Solution><Project Path=\"A/A.csproj\"/></Solution>",
        )
        .unwrap();
        assert!(load(root).is_err());

        fs::write(
            root.join("Sample.slnx"),
            "<Solution><Project Path=\"A/A.csproj\"/></Solution>",
        )
        .unwrap();
        fs::write(
            root.join("A/A.csproj"),
            "<Project Sdk=\"Microsoft.NET.Sdk\"><PropertyGroup><TargetFramework>net9.0</TargetFramework></PropertyGroup><ItemGroup><PackageReference Include=\"x\" /></ItemGroup></Project>",
        )
        .unwrap();
        assert!(load(root).is_err());
    }
}
