//! Strict parser for the conventional Visual Studio 12.00 solution subset.
use anyhow::{Result, bail, ensure};
use regex::Regex;
use std::sync::OnceLock;

const HEADER: &str = "Microsoft Visual Studio Solution File, Format Version 12.00";
const SOLUTION_FOLDER: &str = "66A26720-8FB5-11D2-AA7E-00C04F688DDE";
const CSHARP_PROJECT_TYPES: [&str; 2] = [
    "FAE04EC0-301F-11D3-BF4B-00C04F79EFBC",
    "9A19103F-16F7-4668-BE54-9A1E7A4F7556",
];

/// Parse C# project declarations and return unique, normalized relative paths.
pub(crate) fn paths(text: &str) -> Result<Vec<String>> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.trim_start().lines();
    ensure!(
        lines.next().map(str::trim) == Some(HEADER),
        "El manifiesto .sln no usa el formato de Visual Studio 12.00"
    );

    let mut projects = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for raw_line in lines {
        let line = raw_line.trim();
        if !is_project_declaration(line) {
            continue;
        }

        let captures = project_pattern()
            .captures(line)
            .ok_or_else(|| anyhow::anyhow!("Declaración Project no válida en la solución"))?;
        let project_type = captures["kind"].to_ascii_uppercase();
        let name = &captures["name"];
        let declared_path = &captures["path"];
        ensure!(
            !name.trim().is_empty() && !declared_path.trim().is_empty(),
            "La declaración Project contiene un nombre o una ruta vacíos"
        );

        let path = relative_path(declared_path)?;
        if project_type == SOLUTION_FOLDER || project_type == "2150E333-8FDC-42A3-9474-1A3956D46DE8"
        {
            continue;
        }
        ensure!(
            CSHARP_PROJECT_TYPES.contains(&project_type.as_str()),
            "Tipo de proyecto no compatible en la solución"
        );
        let file_name = path.rsplit('/').next().unwrap_or_default();
        ensure!(
            file_name.len() > ".csproj".len()
                && file_name.to_ascii_lowercase().ends_with(".csproj"),
            "La solución contiene un proyecto que no es C#"
        );

        let key = path.to_lowercase();
        ensure!(
            seen.insert(key),
            "La solución contiene rutas de proyecto duplicadas o en conflicto de mayúsculas"
        );
        projects.push(path);
    }

    ensure!(
        !projects.is_empty(),
        "La solución no contiene proyectos C# compatibles"
    );
    Ok(projects)
}

fn is_project_declaration(line: &str) -> bool {
    let Some(rest) = line.strip_prefix("Project") else {
        return false;
    };
    rest.chars()
        .next()
        .is_none_or(|ch| !ch.is_ascii_alphanumeric() && ch != '_')
}

fn project_pattern() -> &'static Regex {
    static PROJECT: OnceLock<Regex> = OnceLock::new();
    PROJECT.get_or_init(|| {
        Regex::new(
            r#"^Project\("\{(?P<kind>[0-9A-Fa-f]{8}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{12})\}"\)\s*=\s*"(?P<name>[^"]*)"\s*,\s*"(?P<path>[^"]*)"\s*,\s*"\{[0-9A-Fa-f]{8}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{12}\}"$"#,
        )
        .expect("valid Visual Studio project declaration pattern")
    })
}

fn relative_path(value: &str) -> Result<String> {
    ensure!(
        value == value.trim() && !value.chars().any(char::is_control),
        "Ruta de proyecto no válida"
    );
    let slash_path = value.replace('\\', "/");
    ensure!(
        !slash_path.starts_with('/')
            && !slash_path.as_bytes().get(1).is_some_and(
                |colon| *colon == b':' && slash_path.as_bytes()[0].is_ascii_alphabetic()
            ),
        "No se admiten rutas absolutas en la solución"
    );

    let mut parts = Vec::new();
    for part in slash_path.split('/') {
        ensure!(!part.is_empty(), "Ruta de proyecto no válida");
        match part {
            "." => continue,
            ".." => bail!("No se admiten rutas que salgan de la solución"),
            _ => parts.push(part),
        }
    }
    ensure!(!parts.is_empty(), "Ruta de proyecto no válida");
    Ok(parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FOLDER: &str = "66A26720-8FB5-11D2-AA7E-00C04F688DDE";
    const CSHARP: &str = "FAE04EC0-301F-11D3-BF4B-00C04F79EFBC";
    const OTHER: &str = "F2A71F9B-5D33-465A-A702-920D77279786";

    fn declaration(kind: &str, name: &str, path: &str, id: &str) -> String {
        format!(r#"Project("{{{kind}}}") = "{name}", "{path}", "{{{id}}}""#)
    }

    fn solution(declarations: &[String]) -> String {
        format!(
            "{HEADER}\r\n{}\r\nGlobal\r\nEndGlobal\r\n",
            declarations.join("\r\n")
        )
    }

    #[test]
    fn normalizes_bom_crlf_windows_paths_and_dot_segments() -> Result<()> {
        let input = format!(
            "\u{feff}{}",
            solution(&[
                declaration(
                    FOLDER,
                    "Solution Items",
                    "Solution Items",
                    "00000000-0000-0000-0000-000000000001"
                ),
                declaration(
                    CSHARP,
                    "Project.Core",
                    r".\src\.\Project.Core.csproj",
                    "00000000-0000-0000-0000-000000000002"
                ),
                declaration(
                    "9A19103F-16F7-4668-BE54-9A1E7A4F7556",
                    "Worker",
                    r"tools\Worker.csproj",
                    "00000000-0000-0000-0000-000000000003"
                ),
            ])
        );

        assert_eq!(
            paths(&input)?,
            ["src/Project.Core.csproj", "tools/Worker.csproj"]
        );
        Ok(())
    }

    #[test]
    fn rejects_absolute_and_traversing_project_paths() {
        for path in [
            r"C:\src\App.csproj",
            r"\\server\share\App.csproj",
            "/src/App.csproj",
            r"src\..\App.csproj",
        ] {
            let input = solution(&[declaration(
                CSHARP,
                "App",
                path,
                "00000000-0000-0000-0000-000000000001",
            )]);
            assert!(paths(&input).is_err(), "accepted {path}");
        }
    }

    #[test]
    fn rejects_non_csharp_and_unknown_project_types() {
        for declaration in [
            declaration(
                CSHARP,
                "Library",
                "Library.fsproj",
                "00000000-0000-0000-0000-000000000001",
            ),
            declaration(
                OTHER,
                "App",
                "App.csproj",
                "00000000-0000-0000-0000-000000000002",
            ),
        ] {
            assert!(paths(&solution(&[declaration])).is_err());
        }
    }

    #[test]
    fn rejects_malformed_empty_duplicate_and_case_colliding_solutions() {
        assert!(paths(HEADER).is_err());
        assert!(
            paths(&solution(&[declaration(
                FOLDER,
                "Only Folder",
                "Only Folder",
                "00000000-0000-0000-0000-000000000001"
            )]))
            .is_err()
        );
        assert!(paths(&solution(&["Project(".to_owned()])).is_err());

        for second_path in ["App.csproj", "app.csproj"] {
            let input = solution(&[
                declaration(
                    CSHARP,
                    "App",
                    "App.csproj",
                    "00000000-0000-0000-0000-000000000001",
                ),
                declaration(
                    CSHARP,
                    "Other",
                    second_path,
                    "00000000-0000-0000-0000-000000000002",
                ),
            ]);
            assert!(
                paths(&input).is_err(),
                "accepted duplicate path {second_path}"
            );
        }
    }
}
