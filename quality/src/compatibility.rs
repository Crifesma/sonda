//! Read-only visibility for workspaces that cannot be compiled faithfully.
//! Count declarations, never evaluate conditions or load NuGet/MSBuild code.
mod inputs;
use anyhow::{Context, Result, ensure};
use inputs::Inputs;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

#[derive(Default)]
pub(crate) struct Inventory {
    declared: BTreeSet<String>,
    projects: BTreeMap<String, Value>,
    sources: BTreeSet<String>,
    shared: usize,
    inputs: Inputs,
    failed: usize,
}

fn read(path: &Path) -> Result<String> {
    let meta = path.symlink_metadata()?;
    ensure!(
        meta.is_file() && meta.len() <= 2 * 1024 * 1024,
        "Manifiesto no admitido"
    );
    Ok(fs::read_to_string(path)?)
}

fn describe(path: &Path, inputs: &mut Inputs) -> Result<Value> {
    let text = read(path)?;
    let doc = roxmltree::Document::parse(&text)?;
    let root = doc.root_element();
    ensure!(root.has_tag_name("Project"), "Proyecto XML no válido");
    let count = |tag: &str| root.descendants().filter(|n| n.has_tag_name(tag)).count();
    let targets = root
        .descendants()
        .filter(|n| n.has_tag_name("TargetFramework") || n.has_tag_name("TargetFrameworks"))
        .filter_map(|n| n.text())
        .flat_map(|v| v.split(';'))
        .map(str::trim)
        .collect::<BTreeSet<_>>();
    Ok(
        json!({"inputs":inputs.describe(root,path.parent().context("Falta directorio")?),"targets":targets,"sdk":root.attribute("Sdk"),"package_references":count("PackageReference"),
        "project_references":count("ProjectReference"),"compile_items":count("Compile"),
        "entity_framework":root.descendants().any(|n|n.has_tag_name("PackageReference")&&n.attribute("Include").is_some_and(|v|v.starts_with("Microsoft.EntityFrameworkCore")))}),
    )
}

impl Inventory {
    fn visit(&mut self, root: &Path, path: &Path) -> Result<()> {
        let key = path
            .strip_prefix(root)?
            .to_str()
            .context("Ruta no válida")?
            .replace('\\', "/");
        match path.extension().and_then(|s| s.to_str()) {
            Some("cs") => {
                self.sources.insert(key);
            }
            Some("csproj") => {
                self.projects.insert(key, describe(path, &mut self.inputs)?);
            }
            Some("sln" | "slnx") if path.parent() == Some(root) => {
                let text = read(path)?;
                self.declared.extend(crate::solution::declared(
                    path,
                    text.trim_start_matches('\u{feff}'),
                )?);
            }
            Some("props" | "targets") => self.shared += 1,
            _ => (),
        }
        Ok(())
    }

    pub(crate) fn publish(
        self,
        dir: &Path,
        report: &mut Value,
        md: &mut String,
        snapshot: bool,
    ) -> Result<()> {
        let files = report["files"].as_array().context("Falta inventario")?;
        let scanned = files
            .iter()
            .filter_map(|f| f["path"].as_str())
            .collect::<BTreeSet<_>>();
        let missing = self
            .sources
            .iter()
            .filter(|s| !scanned.contains(s.as_str()))
            .collect::<Vec<_>>();
        let outside = self
            .projects
            .keys()
            .filter(|s| !self.declared.contains(*s))
            .collect::<Vec<_>>();
        let packages: u64 = self
            .projects
            .values()
            .filter_map(|p| p["package_references"].as_u64())
            .sum();
        let summary = format!(
            "Proyectos leídos: {} · declarados en la raíz: {} · fuera de la lista: {} · referencias NuGet: {} · C# omitidos: {}/{}.",
            self.projects.len(),
            self.declared.len(),
            outside.len(),
            packages,
            missing.len(),
            self.sources.len()
        );
        let evidence = self.inputs.summary();
        let (mode, note) = if snapshot {
            (
                "entradas reconstruidas",
                "Roslyn parcial. Consulta los diagnósticos y el grafo en SUMMARY.md.",
            )
        } else {
            (
                "solo análisis nativo",
                "Sin diagnósticos de Roslyn ni grafo semántico.",
            )
        };
        let data = json!({"schema":1,"inputs":evidence,"semantic":false,"projects":self.projects,"declared":self.declared,"outside":outside,
            "shared_files":self.shared,"unreadable":self.failed,"csharp_files":self.sources.len(),"omitted":missing});
        fs::write(dir.join("dotnet.json"), serde_json::to_vec(&data)?)?;
        fs::write(
            dir.join("DOTNET.md"),
            format!(
                "# Compatibilidad .NET · incompleto\n\n{summary}\n\nArchivos props/targets: {}. Entradas no interpretadas: {}.\n\nProyectos con obj/project.assets.json no vacío: {}. Directorios coincidentes en caché: {}/{} pares literales distintos. Caché visible: {}. Referencias sin clasificar: {}. La presencia no acredita restauración ni compatibilidad. Para verificar la compilación se necesitan las referencias resueltas y las fuentes generadas de esta revisión.\n\nSolo se inspeccionaron declaraciones visibles. No se ejecutó MSBuild ni se resolvieron paquetes, condiciones o referencias de SDK. {note} [Inventario por proyecto y rutas omitidas](dotnet.json).\n",
                self.shared,
                self.failed,
                self.inputs.assets,
                evidence["matching_directories"],
                evidence["literal_pairs"],
                if evidence["cache_visible"] == true {
                    "sí"
                } else {
                    "no"
                },
                self.inputs.unknown
            ),
        )?;
        report["quality"]["compatibility"] = json!({"semantic":false,"inventory":"dotnet.json"});
        md.push_str(&format!(
            "\n## .NET · {mode}\n\n{summary} [Limitaciones](DOTNET.md).\n"
        ));
        Ok(())
    }
}

pub(crate) fn inspect(root: &Path) -> Inventory {
    let mut inventory = Inventory {
        inputs: Inputs::local(),
        ..Inventory::default()
    };
    for entry in ignore::WalkBuilder::new(root).follow_links(false).build() {
        match entry {
            Ok(item) if item.file_type().is_some_and(|t| t.is_file()) => {
                if inventory.visit(root, item.path()).is_err() {
                    inventory.failed += 1;
                }
            }
            Err(_) => inventory.failed += 1,
            _ => (),
        }
    }
    inventory
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reports_shared_inputs_and_unlisted_sources_without_evaluating_them() -> Result<()> {
        let work = tempfile::tempdir()?;
        let root = work.path();
        fs::write(root.join("Directory.Build.props"), "<Project/>")?;
        fs::write(
            root.join("App.slnx"),
            r#"<Solution><Project Path="App.csproj"/></Solution>"#,
        )?;
        fs::write(
            root.join("App.csproj"),
            r#"<Project Sdk="Microsoft.NET.Sdk.Web"><PropertyGroup><TargetFrameworks>net8.0;net10.0</TargetFrameworks></PropertyGroup><ItemGroup><PackageReference Include="Microsoft.EntityFrameworkCore" /></ItemGroup></Project>"#,
        )?;
        fs::write(root.join("Other.csproj"), "<Project/>")?;
        fs::write(root.join("Other.cs"), "class Other {}")?;
        let mut report = json!({"files":[],"quality":{}});
        let mut md = String::new();
        inspect(root).publish(root, &mut report, &mut md, false)?;
        let data: Value = serde_json::from_slice(&fs::read(root.join("dotnet.json"))?)?;
        assert_eq!(data["shared_files"], 1);
        assert_eq!(data["projects"]["App.csproj"]["entity_framework"], true);
        assert_eq!(data["outside"], json!(["Other.csproj"]));
        assert_eq!(data["omitted"], json!(["Other.cs"]));
        assert_eq!(report["quality"]["compatibility"]["semantic"], false);
        Ok(())
    }
}
