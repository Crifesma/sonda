use serde_json::{Value, json};
use std::path::PathBuf;
use std::{collections::BTreeMap, path::Path};

#[derive(Default)]
pub(super) struct Inputs {
    cache: Option<PathBuf>,
    pairs: BTreeMap<(String, String), bool>,
    pub(super) assets: usize,
    pub(super) unknown: usize,
}

fn local_cache() -> Option<PathBuf> {
    let root = match std::env::var_os("NUGET_PACKAGES") {
        Some(v) => PathBuf::from(v),
        None => PathBuf::from(std::env::var_os("HOME")?).join(".nuget/packages"),
    };
    (root.is_absolute() && directory(&root)).then_some(root)
}

fn directory(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|m| m.is_dir())
}

fn literal(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && !value.starts_with('.')
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn pair(node: roxmltree::Node<'_, '_>) -> Option<(String, String)> {
    let name = node.attribute("Include")?;
    let version = node
        .attribute("Version")
        .or_else(|| node.children().find(|n| n.has_tag_name("Version"))?.text())?;
    (literal(name) && literal(version) && version.as_bytes()[0].is_ascii_digit())
        .then(|| (name.to_ascii_lowercase(), version.to_ascii_lowercase()))
}

impl Inputs {
    pub(super) fn local() -> Self {
        Self {
            cache: local_cache(),
            ..Self::default()
        }
    }

    pub(super) fn describe(&mut self, root: roxmltree::Node<'_, '_>, project: &Path) -> Value {
        let obj = project.join("obj");
        let assets = directory(&obj)
            && obj
                .join("project.assets.json")
                .symlink_metadata()
                .is_ok_and(|m| m.is_file() && m.len() > 0);
        self.assets += usize::from(assets);
        let mut unknown = 0;
        let mut absent = 0;
        for reference in root
            .descendants()
            .filter(|n| n.has_tag_name("PackageReference"))
        {
            if let Some(key) = pair(reference) {
                absent += usize::from(!self.present(key));
            } else {
                unknown += 1;
            }
        }
        self.unknown += unknown;
        json!({"default_assets_present":assets,"unmatched_literals":absent,"unclassified":unknown})
    }

    fn present(&mut self, key: (String, String)) -> bool {
        *self.pairs.entry(key).or_insert_with_key(|(name, version)| {
            self.cache.as_ref().is_some_and(|cache| {
                let package = cache.join(name);
                directory(&package) && directory(&package.join(version))
            })
        })
    }

    pub(super) fn summary(&self) -> Value {
        json!({"cache_visible":self.cache.is_some(),"literal_pairs":self.pairs.len(),
            "matching_directories":self.pairs.values().filter(|&&hit|hit).count(),
            "unclassified":self.unknown,"default_assets_present":self.assets})
    }
}

#[cfg(test)]
mod tests {
    use super::Inputs;
    use anyhow::Result;
    use serde_json::json;
    use std::fs;
    #[test]
    fn counts_literals_once_without_following_dynamic_or_parent_paths() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        fs::create_dir_all(dir.join("pkg/1.0"))?;
        fs::create_dir(dir.join("obj"))?;
        fs::write(dir.join("obj/project.assets.json"), "{}")?;
        let mut inputs = Inputs {
            cache: Some(dir.to_owned()),
            ..Inputs::default()
        };
        let doc = roxmltree::Document::parse(
            r#"<Project>
          <PackageReference Include="Pkg" Version="1.0"/>
          <PackageReference Include="pkg"><Version>1.0</Version></PackageReference>
          <PackageReference Include="other" Version="2.0"/>
          <PackageReference Include=".." Version="1.0"/>
          <PackageReference Include="pkg" Version="1/../../outside"/>
          <PackageReference Include="pkg" Version="$(Version)"/>
        </Project>"#,
        )?;
        assert_eq!(
            inputs.describe(doc.root_element(), dir),
            json!({"default_assets_present":true,"unmatched_literals":1,"unclassified":3})
        );
        assert_eq!(inputs.summary()["literal_pairs"], 2);
        assert_eq!(inputs.summary()["matching_directories"], 1);
        Ok(())
    }
}
