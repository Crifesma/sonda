//! Reconstruct an offline graph using scanner-authored descriptors only.
mod assets;
use super::{
    Manifest, Project,
    descriptor::{self, Descriptor},
    discovery::Files,
    hash, hex_digest, links, private_dir, supervisor,
};
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

struct Input {
    path: PathBuf,
    description: Descriptor,
    parents: BTreeSet<usize>,
}

fn inputs(root: &Path, now: &Files) -> Result<Option<Vec<Input>>> {
    let paths: Vec<_> = now
        .keys()
        .filter(|p| p.extension().is_some_and(|e| e == "csproj"))
        .collect();
    if paths.len() < 2
        || paths.len() > 128
        || now.keys().any(|p| {
            p.extension()
                .is_some_and(|e| e == "props" || e == "targets")
        })
    {
        return Ok(None);
    }
    let mut list = vec![];
    for &path in &paths {
        ensure!(
            path.metadata()?.len() < 1024 * 1024,
            "Proyecto demasiado grande"
        );
        let xml = fs::read_to_string(path)?;
        ensure!(
            hex_digest(xml.as_bytes()) == now[path],
            "Proyecto modificado"
        );
        let Some(description) = descriptor::parse(&xml) else {
            return Ok(None);
        };
        let folder = path.parent().context("Sin carpeta")?;
        let parents = description
            .projects
            .iter()
            .map(|name| {
                let target = links::target(root, folder, name).context("Ruta no válida")?;
                paths
                    .iter()
                    .position(|p| **p == target)
                    .context("Proyecto desconocido")
            })
            .collect::<Result<_>>()?;
        list.push(Input {
            path: path.clone(),
            description,
            parents,
        });
    }
    if !list.iter().any(|i| !i.parents.is_empty())
        || !list.iter().any(|i| {
            !i.description.packages.is_empty()
                && !i.path.with_file_name("obj/project.assets.json").exists()
        })
    {
        return Ok(None);
    }
    super::dependencies::order(&list.iter().map(|i| i.parents.clone()).collect::<Vec<_>>())?;
    Ok(Some(list))
}

fn synthetic(dir: &Path, list: &[Input]) -> Result<()> {
    let mut solution = String::from("<Solution>");
    for (i, item) in list.iter().enumerate() {
        let d = &item.description;
        let web = if d.web { ".Web" } else { "" };
        let mut xml = format!(
            r#"<Project Sdk="Microsoft.NET.Sdk{web}"><PropertyGroup><TargetFramework>{}</TargetFramework></PropertyGroup><ItemGroup>"#,
            d.tfm
        );
        for (id, v) in &d.packages {
            ensure!(
                [id, v].iter().all(|s| s
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))),
                "Paquete no válido"
            );
            xml.push_str(&format!(
                r#"<PackageReference Include="{id}" Version="{v}"/>"#
            ));
        }
        for j in &item.parents {
            xml.push_str(&format!(
                r#"<ProjectReference Include="../{j}/P{j}.csproj"/>"#
            ));
        }
        xml.push_str("</ItemGroup></Project>");
        fs::create_dir(dir.join(i.to_string()))?;
        let path = format!("{i}/P{i}.csproj");
        fs::write(dir.join(&path), xml)?;
        solution.push_str(&format!(r#"<Project Path="{path}"/>"#));
    }
    solution.push_str("</Solution>");
    fs::write(dir.join("Restore.slnx"), solution)?;
    fs::create_dir(dir.join("empty"))?;
    fs::write(
        dir.join("NuGet.Config"),
        "<configuration><packageSources><clear/></packageSources></configuration>",
    )?;
    Ok(())
}

fn restore(dir: &Path, tools: &[PathBuf; 4], cache: &Path) -> Result<()> {
    let log = dir.join("log");
    let mut child = Command::new(&tools[0])
        .current_dir(dir)
        .env_clear()
        .env("HOME", dir)
        .env("DOTNET_CLI_HOME", dir)
        .env("NUGET_PACKAGES", cache)
        .env("DOTNET_CLI_TELEMETRY_OPTOUT", "1")
        .env("DOTNET_NOLOGO", "1")
        .env("DOTNET_PROCESSOR_COUNT", "1")
        .env("DOTNET_EnableDiagnostics", "0")
        .env("DOTNET_GCHeapHardLimit", "5000000")
        .env("DOTNET_GCConserveMemory", "9")
        .arg(tools[1].join("MSBuild.dll"))
        .args([
            "Restore.slnx",
            "-t:Restore",
            "-m:1",
            "-nr:false",
            "-p:NuGetAudit=false",
            "-p:RestoreDisableParallel=true",
            "-p:ImportDirectoryBuildProps=false",
            "-p:ImportDirectoryBuildTargets=false",
            "-p:ImportProjectExtensionProps=false",
            "-p:ImportProjectExtensionTargets=false",
            "-p:ImportDirectoryPackagesProps=false",
            "-p:MSBuildEnableWorkloadResolver=false",
        ])
        .arg(format!(
            "-p:RestoreConfigFile={}",
            dir.join("NuGet.Config").display()
        ))
        .arg(format!("-p:RestoreSources={}", dir.join("empty").display()))
        .stdin(Stdio::null())
        .stdout(fs::File::create(&log)?)
        .stderr(Stdio::null())
        .spawn()?;
    super::wait(&mut child, log).context("No se pudo resolver NuGet localmente")?;
    Ok(())
}

fn project(
    item: &Input,
    m: &mut Manifest,
    refs: Vec<PathBuf>,
    id: usize,
    stage: &Path,
    dest: &Path,
) -> Result<Project> {
    let d = &item.description;
    let folder = item.path.parent().context("Sin carpeta")?;
    let mut sources: Vec<_> = m
        .files
        .keys()
        .filter(|p| p.starts_with(folder) && p.extension().is_some_and(|e| e == "cs"))
        .cloned()
        .collect();
    for name in &d.linked {
        let path = links::target(&m.root, folder, name).context("Origen no válido")?;
        ensure!(
            m.files.contains_key(&path) && !sources.contains(&path),
            "Origen ausente o duplicado"
        );
        sources.push(path);
    }
    if !d.usings.is_empty() {
        let file = format!("global{id}.cs");
        let text: String = d
            .usings
            .iter()
            .map(|s| format!("global using {s};\n"))
            .collect();
        fs::write(stage.join(&file), &text)?;
        m.files
            .insert(dest.join(&file), hex_digest(text.as_bytes()));
        sources.push(dest.join(file));
    }
    for path in &refs {
        if let std::collections::btree_map::Entry::Vacant(e) = m.files.entry(path.clone()) {
            e.insert(hash(path)?);
        }
    }
    let (language, net) = if d.tfm == "net8.0" {
        ("12", "NET8_0")
    } else {
        ("14", "NET10_0")
    };
    let defines = format!("TRACE DEBUG NET NETCOREAPP {net} {net}_OR_GREATER")
        .split_whitespace()
        .map(String::from)
        .collect();
    Ok(Project {
        name: item
            .path
            .file_stem()
            .and_then(|s| s.to_str())
            .context("Nombre no válido")?
            .into(),
        folder: folder.into(),
        language: language.into(),
        exe: d.web || d.exe,
        nullable: d.nullable,
        defines,
        no_warn: d.no_warn.clone(),
        references: refs,
        sources,
        membership: true,
        discovered: true,
    })
}

pub(super) fn prepare(home: &Path, root: &Path, now: &Files) -> Result<Option<PathBuf>> {
    if !home.join("roslyn/runtime.json").is_file() {
        return Ok(None);
    }
    let Some(list) = inputs(root, now)? else {
        return Ok(None);
    };
    let cache = std::env::var_os("NUGET_PACKAGES")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".nuget/packages")))
        .context("Falta NuGet")?
        .canonicalize()?;
    let tools = supervisor::offline_tools(home)?;
    ensure!(
        !cache.starts_with(root)
            && !home.starts_with(root)
            && !cache.to_string_lossy().contains([';', '$', '%']),
        "Caché no válida"
    );
    let structure: Files = now
        .iter()
        .filter(|(p, _)| !p.extension().is_some_and(|e| e == "cs"))
        .map(|(p, h)| (p.clone(), h.clone()))
        .collect();
    let key = hex_digest(&serde_json::to_vec(&(
        "restore-v1",
        root,
        structure,
        &tools,
        &cache,
    ))?);
    let base = home.join("offline-inputs");
    private_dir(&base)?;
    let dest = base.join(key);
    ensure!(!dest.is_symlink(), "Caché no válida");
    let path = dest.join("inputs.json");
    if dest.try_exists()? {
        return Ok(Some(path));
    }
    let work = tempfile::tempdir_in(&base)?;
    let dir = work.path();
    synthetic(dir, &list)?;
    restore(dir, &tools, &cache)?;
    let references = assets::resolve(home, dir, &list, &tools, &cache)?;
    let stage = tempfile::tempdir_in(&base)?;
    let outputs = list
        .iter()
        .enumerate()
        .map(|(id, i)| {
            list.iter()
                .any(|p| p.parents.contains(&id))
                .then(|| i.path.clone())
        })
        .collect();
    let mut m = Manifest {
        root: root.into(),
        files: now.clone(),
        projects: vec![],
        outputs: Some(outputs),
    };
    for (id, (item, refs)) in list.iter().zip(references).enumerate() {
        let p = project(item, &mut m, refs, id, stage.path(), &dest)?;
        m.projects.push(p);
    }
    let bytes = serde_json::to_vec(&m)?;
    fs::write(stage.path().join("inputs.sha256"), hex_digest(&bytes))?;
    fs::write(stage.path().join("inputs.json"), bytes)?;
    fs::rename(stage.path(), dest)?;
    Ok(Some(path))
}

pub(super) fn generate(
    series: &mut super::series::Series,
    home: &Path,
    dir: &Path,
    p: &mut Project,
) -> Result<()> {
    if p.language != "12" {
        return Ok(());
    }
    let mut needed = false;
    for path in &p.sources {
        if fs::read_to_string(path)?.contains("GeneratedRegex") {
            needed = true;
            break;
        }
    }
    if !needed {
        return Ok(());
    }
    let mut req = serde_json::to_value(&*p)?;
    req["Start"] = 0.into();
    req["End"] = 0.into();
    req["Metadata"] = false.into();
    fs::write(dir.join("request"), serde_json::to_vec(&req)?)?;
    let reply = series.run(home, dir, p, "--regex", false)?;
    let generated: Vec<String> = serde_json::from_slice(&fs::read(reply)?)?;
    for (i, text) in generated.iter().enumerate() {
        let file = dir.join(format!("gen{i}.cs"));
        fs::write(&file, text)?;
        p.sources.push(file);
    }
    Ok(())
}
