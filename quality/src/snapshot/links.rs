//! Resolve only known in-root producers. A discovered project path is a
//! temporary graph token, replaced by verified metadata before Roslyn runs.
use super::{Manifest, dependencies, nuget, targets::Framework};
use roxmltree::Node;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

#[derive(Default)]
pub(super) struct Links {
    projects: Vec<String>,
    packages: Vec<String>,
}

impl Links {
    pub(super) fn accept(&mut self, item: Node<'_, '_>) -> Option<()> {
        if item.tag_name().namespace().is_some() || item.has_children() {
            return None;
        }
        let name = item.attribute("Include")?;
        match (item.tag_name().name(), item.attributes().len()) {
            ("ProjectReference", 1) => self.projects.push(name.replace('\\', "/")),
            ("PackageReference", 2) => {
                let version = item.attribute("Version")?;
                if !token(name) || !token(version) {
                    return None;
                }
                self.packages.push(format!("{name}/{version}"));
            }
            _ => return None,
        }
        Some(())
    }
}

fn token(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

pub(super) fn target(root: &Path, folder: &Path, name: &str) -> Option<PathBuf> {
    let mut path = folder.to_owned();
    for part in name.split('/') {
        match part {
            ".." if path != root => {
                path.pop();
            }
            "." => (),
            "" | ".." => return None,
            _ if part.contains([':', '$', '*', '?']) => return None,
            _ => path.push(part),
        }
    }
    Some(path)
}

fn distinct(paths: &[PathBuf]) -> bool {
    let mut names = BTreeSet::new();
    paths.iter().all(|p| {
        p.file_stem()
            .and_then(|s| s.to_str())
            .is_some_and(|s| names.insert(s.to_ascii_lowercase()))
    })
}

fn producer_edges(
    m: &mut Manifest,
    links: &[(Framework, Links)],
    paths: &[PathBuf],
    offset: usize,
) -> Option<Vec<BTreeSet<usize>>> {
    let ids: BTreeMap<_, _> = paths.iter().enumerate().map(|(i, p)| (p, i)).collect();
    let mut edges = vec![BTreeSet::new(); links.len()];
    for (i, (tfm, link)) in links.iter().enumerate() {
        for name in &link.projects {
            let path = target(&m.root, &m.projects[offset + i].folder, name)?;
            let parent = *ids.get(&path)?;
            if *tfm < links[parent].0 || !edges[i].insert(parent) {
                return None;
            }
            m.outputs.as_mut()?[offset + parent] = Some(path);
        }
    }
    Some(edges)
}

pub(super) fn bind(m: &mut Manifest, links: &[(Framework, Links)]) -> Option<()> {
    let offset = m.projects.len() - links.len();
    let paths: Vec<_> = m.projects[offset..]
        .iter()
        .map(dependencies::project_path)
        .collect();
    let edges = producer_edges(m, links, &paths, offset)?;
    let mut upstream = vec![BTreeSet::<usize>::new(); links.len()];
    for i in dependencies::order(&edges).ok()? {
        let mut refs = m.projects[offset + i].references.clone();
        let mut parents = edges[i].clone();
        for &parent in &edges[i] {
            parents.extend(&upstream[parent]);
        }
        let mut packages = BTreeSet::new();
        for &parent in &parents {
            refs.push(paths[parent].clone());
            packages.extend(links[parent].1.packages.iter().cloned());
        }
        upstream[i] = parents;
        packages.extend(links[i].1.packages.iter().cloned());
        let packages = packages.into_iter().collect::<Vec<_>>();
        let tfm = links[i].0.name();
        let assets = if offset == 0 {
            super::restore::local(m, i, &packages, tfm)?
        } else {
            nuget::resolve(m, &packages, tfm)?
        };
        refs.extend(assets);
        let mut seen = BTreeSet::new();
        refs.retain(|p| seen.insert(p.clone()));
        if !distinct(&refs) {
            return None;
        }
        m.projects[offset + i].references = refs;
    }
    Some(())
}
