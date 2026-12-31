//! Narrow offline SDK subset. Never evaluate imports or resolve packages.
use super::{
    Manifest, Project,
    discovery::Files,
    hex_digest,
    links::{self, Links},
    supervisor,
    targets::Framework,
};
use anyhow::{Context, Result, ensure};
use roxmltree::Node;
use std::{
    fs,
    path::{Path, PathBuf},
};

fn plain(node: Node<'_, '_>) -> bool {
    node.tag_name().namespace().is_none() && node.attributes().len() == 0
}

fn parse(xml: &str) -> Option<Properties> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let root = doc.root_element();
    if !root.has_tag_name("Project")
        || root.tag_name().namespace().is_some()
        || root.attributes().len() != 1
        || root.attribute("Sdk") != Some("Microsoft.NET.Sdk")
    {
        return None;
    }
    let mut properties = Properties::default();
    for group in root.children().filter(Node::is_element) {
        properties.group(group)?;
    }
    properties.framework.map(|_| properties)
}

#[derive(Default)]
struct Properties {
    links: Links,
    framework: Option<Framework>,
    nullable: Option<bool>,
    explicit_usings: bool,
}

impl Properties {
    fn group(&mut self, group: Node<'_, '_>) -> Option<()> {
        if !plain(group) {
            return None;
        }
        match group.tag_name().name() {
            "ItemGroup" => group
                .children()
                .filter(Node::is_element)
                .try_for_each(|item| self.links.accept(item)),
            "PropertyGroup" => group
                .children()
                .filter(Node::is_element)
                .try_for_each(|item| self.accept(item)),
            _ => None,
        }
    }

    fn accept(&mut self, prop: Node<'_, '_>) -> Option<()> {
        if !plain(prop) || prop.children().count() != 1 {
            return None;
        }
        match (prop.tag_name().name(), prop.text()?.trim()) {
            ("TargetFramework", tfm) if self.framework.is_none() => {
                self.framework = Some(Framework::parse(tfm)?)
            }
            ("Nullable", "enable") if self.nullable.is_none() => self.nullable = Some(true),
            ("Nullable", "disable") if self.nullable.is_none() => self.nullable = Some(false),
            ("ImplicitUsings", "disable") if !self.explicit_usings => self.explicit_usings = true,
            _ => return None,
        }
        Some(())
    }
}

fn references(home: &Path, m: &Manifest, framework: Framework) -> Result<Option<Vec<PathBuf>>> {
    let dir = match framework {
        Framework::Ten => supervisor::snapshot_reference(home)?,
        Framework::Eight => {
            let mut packs = m.files.keys().filter(|p| {
                p.ends_with("ref/net8.0/System.Runtime.dll")
                    && p.ancestors()
                        .nth(4)
                        .and_then(Path::file_name)
                        .is_some_and(|n| n.eq_ignore_ascii_case("microsoft.netcore.app.ref"))
            });
            let Some(dir) = packs.next().and_then(|p| p.parent()) else {
                return Ok(None);
            };
            if packs.next().is_some() {
                return Ok(None);
            }
            dir.to_path_buf()
        }
    };
    if !dir.ends_with(Path::new("ref").join(framework.name())) || dir.starts_with(&m.root) {
        return Ok(None);
    }
    let mut refs = Vec::new();
    for item in fs::read_dir(&dir)? {
        let path = item?.path();
        if path.extension().is_some_and(|ext| ext == "dll") {
            if !m.files.contains_key(&path) {
                return Ok(None);
            }
            refs.push(path);
        }
    }
    refs.sort();
    Ok(refs
        .contains(&dir.join("System.Runtime.dll"))
        .then_some(refs))
}

fn independent(m: &Manifest, folder: &Path, name: &str) -> bool {
    folder != m.root
        && !m.projects.iter().any(|p| {
            folder.starts_with(&p.folder)
                || p.folder.starts_with(folder)
                || p.name.eq_ignore_ascii_case(name)
        })
        && !m.files.keys().any(|p| p.starts_with(folder))
}

fn append(
    m: &mut Manifest,
    path: &Path,
    digest: &str,
    home: &Path,
    pending: &mut Vec<(Framework, Links)>,
) -> Result<bool> {
    let folder = path.parent().context("Proyecto sin carpeta")?;
    let name = path
        .file_stem()
        .and_then(|n| n.to_str())
        .context("Nombre de proyecto no válido")?;
    if !independent(m, folder, name) {
        return Ok(false);
    }
    let xml = fs::read_to_string(path)?;
    ensure!(
        hex_digest(xml.as_bytes()) == digest,
        "Proyecto modificado durante la lectura"
    );
    let Some(properties) = parse(&xml) else {
        return Ok(false);
    };
    let nullable = properties.nullable.unwrap_or(false);
    let framework = properties.framework.context("Marco no definido")?;
    let Some(refs) = references(home, m, framework)? else {
        return Ok(false);
    };
    pending.push((framework, properties.links));
    let defines = [
        "TRACE",
        "DEBUG",
        "NET",
        "NETCOREAPP",
        "NET10_0",
        "NET10_0_OR_GREATER",
        "NET5_0_OR_GREATER",
        "NET6_0_OR_GREATER",
        "NET7_0_OR_GREATER",
        "NET8_0_OR_GREATER",
        "NET9_0_OR_GREATER",
        "NETCOREAPP1_0_OR_GREATER",
        "NETCOREAPP1_1_OR_GREATER",
        "NETCOREAPP2_0_OR_GREATER",
        "NETCOREAPP2_1_OR_GREATER",
        "NETCOREAPP2_2_OR_GREATER",
        "NETCOREAPP3_0_OR_GREATER",
        "NETCOREAPP3_1_OR_GREATER",
    ];
    let mut symbols = defines.map(String::from).to_vec();
    if framework == Framework::Eight {
        symbols.retain(|s| !s.starts_with("NET10_") && !s.starts_with("NET9_"));
        symbols.push("NET8_0".into());
    }
    m.projects.push(Project {
        name: name.into(),
        folder: folder.into(),
        language: if framework == Framework::Eight {
            "12"
        } else {
            "14"
        }
        .into(),
        exe: false,
        nullable,
        defines: symbols,
        no_warn: vec![],
        references: refs,
        sources: vec![],
        membership: true,
        discovered: true,
    });
    m.outputs
        .as_mut()
        .context("Grafo no disponible")?
        .push(None);
    m.files.insert(path.to_owned(), digest.to_owned());
    Ok(true)
}

pub(super) fn discover(home: &Path, m: &mut Manifest, before: &Files, now: &Files) -> Result<bool> {
    let mut added = now
        .iter()
        .filter(|(p, _)| p.extension().is_some_and(|e| e == "csproj") && !before.contains_key(*p))
        .peekable();
    if added.peek().is_none() {
        return Ok(true);
    }

    let mut pending = Vec::new();
    for (path, digest) in added {
        if !append(m, path, digest, home, &mut pending)? {
            return Ok(false);
        }
    }
    Ok(links::bind(m, &pending).is_some())
}

#[cfg(test)]
mod tests {
    fn nullable(xml: &str) -> Option<bool> {
        super::parse(xml).map(|p| p.nullable.unwrap_or(false))
    }
    #[test]
    fn only_plain_libraries() {
        let wrap = |extra: &str| {
            format!(
                r#"<Project Sdk="Microsoft.NET.Sdk"><PropertyGroup><TargetFramework>net10.0</TargetFramework>{extra}</PropertyGroup></Project>"#
            )
        };
        assert_eq!(nullable(&wrap("")), Some(false));
        assert_eq!(nullable(&wrap("<Nullable>enable</Nullable>")), Some(true));
        for extra in [
            "<Import/>",
            "<TargetFramework>net10.0</TargetFramework>",
            "<ImplicitUsings>enable</ImplicitUsings>",
            "<Nullable Condition='x'>enable</Nullable>",
        ] {
            assert_eq!(nullable(&wrap(extra)), None);
        }
    }
}
