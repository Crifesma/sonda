//! A deliberately small, inert subset of SDK project descriptors.
//!
//! This parser does not evaluate MSBuild. Any setting or item that could add
//! compiler inputs outside this descriptor is rejected rather than guessed.
use roxmltree::{Document, Node};

const IMPLICIT_USINGS: [&str; 7] = [
    "System",
    "System.Collections.Generic",
    "System.IO",
    "System.Linq",
    "System.Net.Http",
    "System.Threading",
    "System.Threading.Tasks",
];

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Descriptor {
    pub(super) web: bool,
    pub(super) tfm: String,
    pub(super) exe: bool,
    pub(super) nullable: bool,
    pub(super) no_warn: Vec<String>,
    pub(super) usings: Vec<String>,
    pub(super) packages: Vec<(String, String)>,
    pub(super) projects: Vec<String>,
    pub(super) linked: Vec<String>,
}

pub(super) fn parse(xml: &str) -> Option<Descriptor> {
    let document = Document::parse(xml).ok()?;
    let root = document.root_element();
    if !root.has_tag_name("Project")
        || root.tag_name().namespace().is_some()
        || !attributes(&root, &["Sdk"])
    {
        return None;
    }
    let sdk = root.attribute("Sdk")?;
    let web = match sdk {
        "Microsoft.NET.Sdk" => false,
        "Microsoft.NET.Sdk.Web" => true,
        _ => return None,
    };

    let mut state = State {
        descriptor: Descriptor {
            web,
            ..Descriptor::default()
        },
        tfm: None,
        output_exe: None,
        nullable: None,
        implicit_usings: None,
        no_warn: None,
    };
    for group in root.children().filter(Node::is_element) {
        if group.tag_name().namespace().is_some() {
            return None;
        }
        match group.tag_name().name() {
            "PropertyGroup" => state.property_group(group)?,
            "ItemGroup" => state.item_group(group)?,
            _ => return None,
        }
    }
    state.finish()
}

struct State {
    descriptor: Descriptor,
    tfm: Option<String>,
    output_exe: Option<bool>,
    nullable: Option<bool>,
    implicit_usings: Option<bool>,
    no_warn: Option<Vec<String>>,
}

impl State {
    fn property_group(&mut self, group: Node<'_, '_>) -> Option<()> {
        if !attributes(&group, &["Condition"]) || !valid_condition(&group) {
            return None;
        }
        let conditioned = group.attribute("Condition").is_some();
        for property in group.children().filter(Node::is_element) {
            self.property(property, conditioned)?;
        }
        Some(())
    }

    fn property(&mut self, property: Node<'_, '_>, group_conditioned: bool) -> Option<()> {
        if property.tag_name().namespace().is_some()
            || !attributes(&property, &["Condition"])
            || !valid_condition(&property)
            || property.children().any(|n| n.is_element())
        {
            return None;
        }
        let name = property.tag_name().name();
        let conditioned = group_conditioned || property.attribute("Condition").is_some();
        let value = property.text()?.trim();
        match name {
            "TargetFramework" if !conditioned && self.tfm.is_none() => {
                if !matches!(value, "net8.0" | "net10.0") {
                    return None;
                }
                self.tfm = Some(value.to_owned());
            }
            "OutputType" if !conditioned && self.output_exe.is_none() => {
                self.output_exe = Some(match value {
                    "Exe" => true,
                    "Library" => false,
                    _ => return None,
                });
            }
            "Nullable" if !conditioned && self.nullable.is_none() => {
                self.nullable = Some(match value {
                    "enable" => true,
                    "disable" => false,
                    _ => return None,
                });
            }
            "ImplicitUsings" if !conditioned && self.implicit_usings.is_none() => {
                self.implicit_usings = Some(match value {
                    "enable" => true,
                    "disable" => false,
                    _ => return None,
                });
            }
            "NoWarn" if !conditioned && self.no_warn.is_none() => {
                self.no_warn = Some(parse_no_warn(value)?);
            }
            "LangVersion" if !conditioned && value == "latest" => (),
            "AzureFunctionsVersion" if !conditioned && value == "v4" => (),
            // These values affect packaging/version metadata, not source compilation.
            "IncludeSourceRevisionInInformationalVersion"
            | "InformationalVersion"
            | "IsPackable"
            | "IsTestProject"
            | "SourceRevisionId"
            | "Version" => (),
            _ => return None,
        }
        Some(())
    }

    fn item_group(&mut self, group: Node<'_, '_>) -> Option<()> {
        if !attributes(&group, &["Condition"]) || !valid_condition(&group) {
            return None;
        }
        let conditioned = group.attribute("Condition").is_some();
        for item in group.children().filter(Node::is_element) {
            self.item(item, conditioned)?;
        }
        Some(())
    }

    fn item(&mut self, item: Node<'_, '_>, group_conditioned: bool) -> Option<()> {
        if item.tag_name().namespace().is_some() {
            return None;
        }
        let item_conditioned = group_conditioned || item.attribute("Condition").is_some();
        if !valid_condition(&item) {
            return None;
        }
        match item.tag_name().name() {
            "Compile" => self.compile(item, item_conditioned),
            "Using" if !item_conditioned => {
                if !attributes(&item, &["Include"]) {
                    return None;
                }
                let name = item.attribute("Include")?;
                if !namespace_name(name) || item.children().any(|n| n.is_element()) {
                    return None;
                }
                self.descriptor.usings.push(name.to_owned());
                Some(())
            }
            "ProjectReference" if !item_conditioned => {
                if !attributes(&item, &["Include"]) {
                    return None;
                }
                let include = literal_path(item.attribute("Include")?, Some(".csproj"))?;
                if !metadata(&item, &["PrivateAssets"])?
                    .iter()
                    .all(|&(name, value)| name == "PrivateAssets" && value == "all")
                {
                    return None;
                }
                self.descriptor.projects.push(include);
                Some(())
            }
            "PackageReference" if !item_conditioned => {
                if !attributes(&item, &["Include", "Version", "OutputItemType"]) {
                    return None;
                }
                let id = item.attribute("Include")?;
                let version = item.attribute("Version")?;
                if !package_id(id) || !package_version(version) {
                    return None;
                }
                if !metadata(&item, &["PrivateAssets"])?
                    .iter()
                    .all(|&(name, value)| name == "PrivateAssets" && value == "all")
                {
                    return None;
                }
                self.descriptor
                    .packages
                    .push((id.to_owned(), version.to_owned()));
                Some(())
            }
            // SDK-managed non-source items may carry ordinary IDE/deployment
            // metadata. They are not compiler inputs and are never evaluated.
            "Content" | "None" => {
                if !attributes(
                    &item,
                    &[
                        "Include",
                        "Update",
                        "CopyToOutputDirectory",
                        "CopyToPublishDirectory",
                    ],
                ) {
                    return None;
                }
                let include = item
                    .attribute("Include")
                    .or_else(|| item.attribute("Update"))?;
                if include.is_empty() {
                    return None;
                }
                metadata(
                    &item,
                    &[
                        "CopyToOutputDirectory",
                        "CopyToPublishDirectory",
                        "Link",
                        "Visible",
                    ],
                )?;
                Some(())
            }
            "EmbeddedResource" => {
                if !attributes(&item, &["Include", "Update"]) {
                    return None;
                }
                let include = item
                    .attribute("Include")
                    .or_else(|| item.attribute("Update"))?;
                if !literal_item_path(include) {
                    return None;
                }
                metadata(
                    &item,
                    &[
                        "Generator",
                        "LastGenOutput",
                        "LogicalName",
                        "ManifestResourceName",
                    ],
                )?;
                Some(())
            }
            "AssemblyAttribute" => {
                if !attributes(&item, &["Include"]) {
                    return None;
                }
                let include = item.attribute("Include")?;
                if !matches!(
                    include,
                    "System.Reflection.AssemblyMetadataAttribute"
                        | "System.Runtime.CompilerServices.InternalsVisibleTo"
                ) {
                    return None;
                }
                metadata(&item, &["_Parameter1", "_Parameter2"])?;
                Some(())
            }
            _ => None,
        }
    }

    fn compile(&mut self, item: Node<'_, '_>, conditioned: bool) -> Option<()> {
        if conditioned || !attributes(&item, &["Include", "Update"]) {
            return None;
        }
        let include = item.attribute("Include");
        let update = item.attribute("Update");
        if include.is_some() == update.is_some() {
            return None;
        }
        let path = include.or(update)?;
        if !literal_item_path(path) {
            return None;
        }
        metadata(
            &item,
            &[
                "AutoGen",
                "DependentUpon",
                "DesignTime",
                "Generator",
                "Link",
                "SubType",
                "Visible",
            ],
        )?;
        if include.is_some() {
            if !path.ends_with(".cs") {
                return None;
            }
            self.descriptor.linked.push(path.replace('\\', "/"));
        }
        Some(())
    }

    fn finish(mut self) -> Option<Descriptor> {
        self.descriptor.tfm = self.tfm?;
        self.descriptor.exe = self.output_exe.unwrap_or(self.descriptor.web);
        self.descriptor.nullable = self.nullable.unwrap_or(false);
        self.descriptor.no_warn = self.no_warn.unwrap_or_default();
        if self.implicit_usings.unwrap_or(false) {
            let mut usings = IMPLICIT_USINGS
                .into_iter()
                .map(str::to_owned)
                .collect::<Vec<_>>();
            usings.append(&mut self.descriptor.usings);
            self.descriptor.usings = usings;
        }
        Some(self.descriptor)
    }
}

fn attributes(node: &Node<'_, '_>, allowed: &[&str]) -> bool {
    node.attributes()
        .all(|attribute| attribute.namespace().is_none() && allowed.contains(&attribute.name()))
}

fn valid_condition(node: &Node<'_, '_>) -> bool {
    node.attribute("Condition")
        .is_none_or(|condition| !condition.trim().is_empty())
}

fn metadata<'a, 'input>(
    item: &Node<'a, 'input>,
    allowed: &[&str],
) -> Option<Vec<(&'a str, &'a str)>> {
    let mut values = Vec::new();
    for child in item.children().filter(Node::is_element) {
        if child.tag_name().namespace().is_some()
            || child.attributes().next().is_some()
            || child.children().any(|n| n.is_element())
        {
            return None;
        }
        let name = child.tag_name().name();
        if !allowed.contains(&name) {
            return None;
        }
        values.push((name, child.text().unwrap_or_default().trim()));
    }
    Some(values)
}

fn literal_item_path(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with(['/', '\\'])
        && !value
            .bytes()
            .any(|byte| matches!(byte, b'$' | b'%' | b'*' | b'?' | b';' | b'[' | b']' | b'@'))
}

fn literal_path(value: &str, extension: Option<&str>) -> Option<String> {
    if !literal_item_path(value) || value.contains(':') {
        return None;
    }
    let normalized = value.replace('\\', "/");
    if extension.is_some_and(|extension| !normalized.ends_with(extension)) {
        return None;
    }
    Some(normalized)
}

fn namespace_name(value: &str) -> bool {
    !value.is_empty()
        && value.split('.').all(|part| {
            let mut bytes = part.bytes();
            bytes
                .next()
                .is_some_and(|first| first.is_ascii_alphabetic() || first == b'_')
                && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        })
}

fn package_id(value: &str) -> bool {
    token(value)
}

fn package_version(value: &str) -> bool {
    value.as_bytes().first().is_some_and(u8::is_ascii_digit) && token(value)
}

fn token(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

fn parse_no_warn(value: &str) -> Option<Vec<String>> {
    let literals = if let Some(rest) = value.strip_prefix("$(NoWarn)") {
        if rest.is_empty() {
            return Some(Vec::new());
        }
        rest.strip_prefix(';')?
    } else {
        value
    };
    if literals.is_empty() {
        return Some(Vec::new());
    }
    literals
        .split(';')
        .map(|item| {
            let item = item.trim();
            token(item).then(|| item.to_owned())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_small_sdk_descriptor_in_document_order() {
        let descriptor = parse(
            r#"<Project Sdk="Microsoft.NET.Sdk"><PropertyGroup><TargetFramework>net10.0</TargetFramework><Nullable>enable</Nullable><ImplicitUsings>enable</ImplicitUsings><NoWarn>$(NoWarn);CS1591;IDE0005</NoWarn></PropertyGroup><ItemGroup><Using Include="Example.Tools"/><ProjectReference Include="..\Core\Core.csproj"/><PackageReference Include="Example.Package" Version="2.1.0"/><Compile Include="..\Shared\Linked.cs"/></ItemGroup></Project>"#,
        )
        .expect("supported descriptor");
        assert_eq!(descriptor.tfm, "net10.0");
        assert!(descriptor.nullable);
        assert_eq!(descriptor.no_warn, ["CS1591", "IDE0005"]);
        assert_eq!(descriptor.usings[7], "Example.Tools");
        assert_eq!(descriptor.projects, ["../Core/Core.csproj"]);
        assert_eq!(
            descriptor.packages,
            [("Example.Package".into(), "2.1.0".into())]
        );
        assert_eq!(descriptor.linked, ["../Shared/Linked.cs"]);
    }

    #[test]
    fn rejects_unknown_or_conditional_compiler_inputs() {
        for xml in [
            r#"<Project Sdk="Microsoft.NET.Sdk"><PropertyGroup><TargetFramework>net8.0</TargetFramework><DefineConstants>UNSAFE</DefineConstants></PropertyGroup></Project>"#,
            r#"<Project Sdk="Microsoft.NET.Sdk"><PropertyGroup><TargetFramework>net8.0</TargetFramework></PropertyGroup><ItemGroup><Compile Include="File.cs" Condition="'$(Configuration)' == 'Debug'"/></ItemGroup></Project>"#,
            r#"<Project Sdk="Microsoft.NET.Sdk"><PropertyGroup><TargetFramework>net8.0</TargetFramework></PropertyGroup><ItemGroup><PackageReference Include="Example.Package" Version="$(PackageVersion)"/></ItemGroup></Project>"#,
        ] {
            assert!(parse(xml).is_none());
        }
    }
}
