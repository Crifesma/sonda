//! Reconstruct declared edges only between reviewed compiler inputs.
use super::{Manifest, dependencies::project_path, hex_digest, links::target};
use anyhow::{Context, Result, ensure};
use roxmltree::Node;
use std::{collections::BTreeMap, fs, path::PathBuf};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Framework {
    Eight,
    Ten,
}

impl Framework {
    pub(super) fn parse(name: &str) -> Option<Self> {
        match name {
            "net8.0" => Some(Self::Eight),
            "net10.0" => Some(Self::Ten),
            _ => None,
        }
    }
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Eight => "net8.0",
            Self::Ten => "net10.0",
        }
    }
}

fn direct(node: Node<'_, '_>, group: &str) -> bool {
    node.parent_element().is_some_and(|parent| {
        parent.has_tag_name(group)
            && parent.attributes().len() == 0
            && parent.parent_element() == Some(node.document().root_element())
    })
}

fn framework(root: Node<'_, '_>) -> Option<Framework> {
    let mut declarations = root
        .descendants()
        .filter(|n| matches!(n.tag_name().name(), "TargetFramework" | "TargetFrameworks"));
    let node = declarations.next()?;
    if declarations.next().is_some()
        || !node.has_tag_name("TargetFramework")
        || !direct(node, "PropertyGroup")
        || node.attributes().len() != 0
        || node.children().count() != 1
    {
        return None;
    }
    Framework::parse(node.text()?.trim())
}

struct Declaration {
    framework: Option<Framework>,
    parents: Vec<(usize, bool)>,
}

fn read(m: &Manifest, id: usize, ids: &BTreeMap<PathBuf, usize>) -> Result<Declaration> {
    let project = &m.projects[id];
    let file = project_path(project);
    let xml = fs::read_to_string(&file)?;
    ensure!(
        m.files.get(&file) == Some(&hex_digest(xml.as_bytes())),
        "Proyecto modificado durante la lectura"
    );
    let doc = roxmltree::Document::parse(&xml)?;
    let mut parents = Vec::new();
    for node in doc
        .descendants()
        .filter(|n| n.has_tag_name("ProjectReference"))
    {
        let name = node
            .attribute("Include")
            .context("Referencia sin destino")?;
        let path = target(&m.root, &project.folder, &name.replace('\\', "/"))
            .context("Ruta de proyecto no válida")?;
        let parent = *ids.get(&path).context("Proyecto no exportado")?;
        let simple =
            direct(node, "ItemGroup") && node.attributes().len() == 1 && !node.has_children();
        parents.push((parent, simple));
    }
    Ok(Declaration {
        framework: framework(doc.root_element()),
        parents,
    })
}

pub(super) fn bind(m: &mut Manifest) -> Result<usize> {
    let Some(outputs) = &m.outputs else {
        return Ok(0);
    };
    let ids: BTreeMap<_, _> = m
        .projects
        .iter()
        .enumerate()
        .map(|(i, p)| (project_path(p), i))
        .collect();
    ensure!(
        ids.len() == m.projects.len() && ids.keys().all(|path| m.files.contains_key(path)),
        "Proyecto no registrado"
    );
    let declared = (0..m.projects.len())
        .map(|id| read(m, id, &ids))
        .collect::<Result<Vec<_>>>()?;
    let mut count = 0;
    for (project, links) in m.projects.iter_mut().zip(&declared) {
        for &(id, simple) in &links.parents {
            let output = outputs[id]
                .as_ref()
                .context("Falta referencia de compilación")?;
            let pair = links.framework.zip(declared[id].framework);
            ensure!(
                pair.is_none_or(|(consumer, parent)| consumer >= parent),
                "Versiones .NET incompatibles"
            );
            if !project.references.contains(output) {
                ensure!(
                    simple && pair.is_some(),
                    "Referencia sin configuración verificada"
                );
                project.references.push(output.clone());
                count += 1;
            }
        }
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conditional_or_multiple_targets_are_not_inferred() {
        for value in [
            "<TargetFramework Condition='x'>net8.0</TargetFramework>",
            "<TargetFrameworks>net8.0;net10.0</TargetFrameworks>",
            "<TargetFramework>net8.0</TargetFramework><TargetFramework>net10.0</TargetFramework>",
        ] {
            let text = format!("<Project><PropertyGroup>{value}</PropertyGroup></Project>");
            let doc = roxmltree::Document::parse(&text).unwrap();
            assert!(framework(doc.root_element()).is_none());
        }
    }
}
