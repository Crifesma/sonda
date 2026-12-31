//! Static API-call links for literal JavaScript and C# routes.
//!
//! Route text is kept in memory only. Persisted edge symbols identify only the
//! HTTP method, so neither URL nor query values are copied into the graph.

use super::{
    Edge, GraphBuild, Source, SourceLanguage, node_text, parser_for, push_named_children,
    script_grammar, source_grammar, string_contents, vue_scripts,
};
use anyhow::Result;
use std::collections::HashMap;
use tree_sitter::{Language, Node};

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct RouteKey {
    method: String,
    path: String,
}

#[derive(Clone, Debug)]
struct Endpoint {
    key: RouteKey,
    line: usize,
}

#[derive(Clone, Debug)]
struct ClientCall {
    key: RouteKey,
    line: usize,
}

type Routes = HashMap<RouteKey, Vec<(String, usize)>>;

/// Connect only uniquely matched literal calls. A repeated route, even
/// within one file, is not enough to choose the handler.
pub(super) fn connect(sources: &[Source], data: &mut GraphBuild) -> Result<()> {
    let clients: Vec<_> = sources
        .iter()
        .filter(|s| {
            s.language != SourceLanguage::CSharp
                && (s.text.contains("fetch") || s.text.contains("axios"))
        })
        .collect();
    if clients.is_empty() {
        return Ok(());
    }
    let endpoints = index(sources)?;
    if !endpoints.is_empty() {
        for source in clients {
            for call in client_calls(source)? {
                link(source, call, &endpoints, data);
            }
        }
    }
    Ok(())
}

fn index(sources: &[Source]) -> Result<Routes> {
    let mut endpoints = Routes::new();
    for source in sources.iter().filter(|s| {
        s.language == SourceLanguage::CSharp && (s.text.contains("Map") || s.text.contains("Http"))
    }) {
        for endpoint in csharp_endpoints(source)? {
            endpoints
                .entry(endpoint.key)
                .or_default()
                .push((source.path.clone(), endpoint.line));
        }
    }
    Ok(endpoints)
}

fn link(source: &Source, call: ClientCall, endpoints: &Routes, data: &mut GraphBuild) {
    let Some(matches) = endpoints.get(&call.key) else {
        return;
    };
    let [(path, endpoint_line)] = matches.as_slice() else {
        data.unresolved += 1;
        return;
    };
    data.edges.insert(Edge {
        src: source.path.clone(),
        dst: path.clone(),
        kind: "calls_api".to_owned(),
        symbol: method_symbol(&call.key.method),
        line: call.line,
        evidence: format!("static literal API path; endpoint line {endpoint_line}"),
    });
}

fn method_symbol(method: &str) -> String {
    format!("api_{}", method.to_ascii_lowercase())
}

fn client_calls(source: &Source) -> Result<Vec<ClientCall>> {
    let mut calls = Vec::new();
    if source.language == SourceLanguage::Vue {
        for ((script, typescript), line_offset, tsx) in vue_scripts(&source.text) {
            collect_client_calls(
                script,
                line_offset,
                script_grammar(typescript, tsx),
                &mut calls,
            )?;
        }
    } else {
        collect_client_calls(&source.text, 0, source_grammar(source.language), &mut calls)?;
    }
    Ok(calls)
}

fn collect_client_calls(
    text: &str,
    line_offset: usize,
    grammar: Language,
    calls: &mut Vec<ClientCall>,
) -> Result<()> {
    let mut parser = parser_for(grammar)?;
    let Some(tree) = parser.parse(text, None) else {
        return Ok(());
    };
    if tree.root_node().has_error() {
        return Ok(());
    }
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        if node.kind() == "call_expression"
            && let Some(call) = parse_client_call(node, text, line_offset)
        {
            calls.push(call);
        }
        push_named_children(node, &mut stack);
    }
    Ok(())
}

fn parse_client_call(node: Node<'_>, text: &str, line_offset: usize) -> Option<ClientCall> {
    let function = node.child_by_field_name("function")?;
    let arguments = node.child_by_field_name("arguments")?;
    let argument_nodes = named_children(arguments);
    if argument_nodes.is_empty() {
        return None;
    }

    let (url_node, method) = match node_text(function, text).as_str() {
        "fetch" => (
            *argument_nodes.first()?,
            request_method(argument_nodes.get(1).copied(), text)?,
        ),
        "axios" | "axios.request" => parse_axios_default(&argument_nodes, text)?,
        member => {
            let method = axios_method(member.strip_prefix("axios.")?)?;
            let config = if matches!(method, "POST" | "PUT" | "PATCH") {
                2
            } else {
                1
            };
            if argument_nodes
                .get(config)
                .is_some_and(|&options| !local_config(options, text))
            {
                return None;
            }
            (*argument_nodes.first()?, method.to_owned())
        }
    };
    let path = match url_node.kind() {
        "string" => normalize_client_path(&string_contents(node_text(url_node, text)))?,
        _ => return None,
    };
    let method = normalize_method(&method)?;
    Some(ClientCall {
        key: RouteKey { method, path },
        line: line_offset + node.start_position().row + 1,
    })
}

fn local_config(node: Node<'_>, text: &str) -> bool {
    node.kind() == "object"
        && matches!(
            object_property_optional(node, text, "baseURL"),
            Property::Missing
        )
}

fn parse_axios_default<'tree>(
    arguments: &[Node<'tree>],
    text: &str,
) -> Option<(Node<'tree>, String)> {
    let first = *arguments.first()?;
    if first.kind() == "object" && local_config(first, text) {
        let url = object_property(first, text, "url")?;
        let method = configured_method(first, text)?.unwrap_or_else(|| "GET".to_owned());
        return Some((url, method));
    }
    Some((first, request_method(arguments.get(1).copied(), text)?))
}

fn request_method(config: Option<Node<'_>>, text: &str) -> Option<String> {
    let Some(options) = config else {
        return Some("GET".into());
    };
    if !local_config(options, text) {
        return None;
    }
    Some(configured_method(options, text)?.unwrap_or_else(|| "GET".into()))
}

fn axios_method(method: &str) -> Option<&'static str> {
    match method {
        "get" => Some("GET"),
        "post" => Some("POST"),
        "put" => Some("PUT"),
        "patch" => Some("PATCH"),
        "delete" => Some("DELETE"),
        "head" => Some("HEAD"),
        "options" => Some("OPTIONS"),
        _ => None,
    }
}

fn configured_method(object: Node<'_>, text: &str) -> Option<Option<String>> {
    match object_property_optional(object, text, "method") {
        Property::Missing => Some(None),
        Property::Value(value) => Some(Some(normalize_method(&literal_string(value, text)?)?)),
        Property::Ambiguous => None,
    }
}

#[derive(Clone, Copy)]
enum Property<'tree> {
    Missing,
    Value(Node<'tree>),
    Ambiguous,
}

fn object_property<'tree>(object: Node<'tree>, text: &str, key: &str) -> Option<Node<'tree>> {
    match object_property_optional(object, text, key) {
        Property::Value(value) => Some(value),
        Property::Missing | Property::Ambiguous => None,
    }
}

fn object_property_optional<'tree>(object: Node<'tree>, text: &str, key: &str) -> Property<'tree> {
    let mut found = None;
    for child in named_children(object) {
        if child.kind() != "pair" {
            return Property::Ambiguous;
        }
        let Some(name) = child.child_by_field_name("key") else {
            continue;
        };
        if name.kind() == "computed_property_name" {
            return Property::Ambiguous;
        }
        if node_text(name, text).trim_matches(['\'', '"']) == key {
            if found.is_some() {
                return Property::Ambiguous;
            }
            found = child.child_by_field_name("value");
        }
    }
    found.map_or(Property::Missing, Property::Value)
}

fn literal_string(node: Node<'_>, text: &str) -> Option<String> {
    (node.kind() == "string")
        .then(|| string_contents(node_text(node, text)))
        .filter(|value| !value.is_empty())
}

fn normalize_method(raw: &str) -> Option<String> {
    let method = raw.trim().to_ascii_uppercase();
    matches!(
        method.as_str(),
        "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS"
    )
    .then_some(method)
}

fn normalize_client_path(raw: &str) -> Option<String> {
    if !raw.starts_with('/') || raw.starts_with("//") {
        return None;
    }
    let path = raw.split(['?', '#']).next()?;
    normalize_static_path(path, false)
}

fn normalize_server_path(raw: &str) -> Option<String> {
    let path = raw.trim();
    if let Some(relative) = path.strip_prefix("~/") {
        return normalize_static_path(relative, true);
    }
    normalize_static_path(path, true)
}

fn normalize_static_path(raw: &str, allow_relative: bool) -> Option<String> {
    if raw.is_empty()
        || raw.contains("//")
        || raw.contains(['?', '#', '\\', '%', '{', '}', '[', ']', '*', ':', '\0'])
        || raw.chars().any(char::is_control)
        || (!allow_relative && !raw.starts_with('/'))
    {
        return None;
    }
    let mut segments = Vec::new();
    for segment in raw.trim_start_matches('/').split('/') {
        if segment.is_empty() {
            continue;
        }
        if segment == "." || segment == ".." {
            return None;
        }
        segments.push(segment);
    }
    if segments.is_empty() {
        return Some("/".to_owned());
    }
    Some(format!("/{}", segments.join("/")).to_ascii_lowercase())
}

fn csharp_endpoints(source: &Source) -> Result<Vec<Endpoint>> {
    let mut parser = parser_for(tree_sitter_c_sharp::LANGUAGE.into())?;
    let Some(tree) = parser.parse(&source.text, None) else {
        return Ok(Vec::new());
    };
    if tree.root_node().has_error() {
        return Ok(Vec::new());
    }

    let mut endpoints = Vec::new();
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        if node.kind() == "invocation_expression"
            && let Some(endpoint) = minimal_endpoint(source, node)
        {
            endpoints.push(endpoint);
        }
        if node.kind() == "class_declaration" {
            endpoints.extend(controller_endpoints(source, node));
        }
        push_named_children(node, &mut stack);
    }
    Ok(endpoints)
}

pub(super) fn minimal_route(source: &Source, node: Node<'_>) -> bool {
    minimal_endpoint(source, node).is_some()
}
pub(super) fn http_action(node: Node<'_>, text: &str) -> bool {
    direct_attributes(node)
        .iter()
        .filter_map(|a| csharp_attribute(*a, text))
        .any(|(name, _)| controller_method(&name).is_some())
}

fn minimal_endpoint(source: &Source, node: Node<'_>) -> Option<Endpoint> {
    let function = node.child_by_field_name("function")?;
    let target = node_text(function, &source.text);
    let (receiver, method_name) = target.split_once('.')?;
    if !matches!(receiver, "app" | "endpoints" | "routes") {
        return None;
    }
    let method = match method_name {
        "MapGet" => "GET",
        "MapPost" => "POST",
        "MapPut" => "PUT",
        "MapPatch" => "PATCH",
        "MapDelete" => "DELETE",
        _ => return None,
    };
    let arguments = node.child_by_field_name("arguments")?;
    let route = csharp_argument_value(arguments, 0)?;
    let path = normalize_server_path(&csharp_literal(route, &source.text)?)?;
    Some(Endpoint {
        key: RouteKey {
            method: method.to_owned(),
            path,
        },
        line: node.start_position().row + 1,
    })
}

fn controller_endpoints(source: &Source, class: Node<'_>) -> Vec<Endpoint> {
    let Some(body) = class.child_by_field_name("body") else {
        return vec![];
    };
    let Some(prefix) = controller_prefix(class, &source.text) else {
        return vec![];
    };
    named_children(body)
        .into_iter()
        .filter(|n| n.kind() == "method_declaration")
        .flat_map(|method| action_endpoints(method, &prefix, &source.text))
        .collect()
}

fn controller_prefix(class: Node<'_>, text: &str) -> Option<String> {
    let name = node_text(class.child_by_field_name("name")?, text);
    let controller = name.strip_suffix("Controller").unwrap_or(&name);
    let mut prefix = None;
    for attr in direct_attributes(class) {
        let (key, route) = csharp_attribute(attr, text)?;
        if key != "Route" {
            continue;
        }
        let AttributeRoute::Static(route) = route else {
            return None;
        };
        if prefix.is_some() {
            return None;
        }
        prefix = Some(normalize_server_path(
            &route.replace("[controller]", controller),
        )?);
    }
    Some(prefix.unwrap_or_default())
}

fn action_endpoints(node: Node<'_>, prefix: &str, text: &str) -> Vec<Endpoint> {
    let attrs: Vec<_> = direct_attributes(node)
        .into_iter()
        .filter_map(|a| csharp_attribute(a, text))
        .collect();
    if attrs
        .iter()
        .any(|(name, _)| matches!(name.as_str(), "Route" | "NonAction"))
    {
        return vec![];
    }
    attrs
        .into_iter()
        .filter_map(|(name, route)| {
            let method = controller_method(&name)?.to_owned();
            let path = match route {
                AttributeRoute::Invalid => return None,
                AttributeRoute::Missing => prefix.to_owned(),
                AttributeRoute::Static(s)
                    if s.starts_with('/') || s.starts_with("~/") || prefix.is_empty() =>
                {
                    s
                }
                AttributeRoute::Static(s) => format!("{}/{}", prefix.trim_end_matches('/'), s),
            };
            Some(Endpoint {
                key: RouteKey {
                    method,
                    path: normalize_server_path(&path)?,
                },
                line: node.start_position().row + 1,
            })
        })
        .collect()
}

fn direct_attributes(node: Node<'_>) -> Vec<Node<'_>> {
    let mut attributes = Vec::new();
    for child in named_children(node) {
        if child.kind() == "attribute_list" {
            attributes.extend(
                named_children(child)
                    .into_iter()
                    .filter(|attribute| attribute.kind() == "attribute"),
            );
        }
    }
    attributes
}

enum AttributeRoute {
    Missing,
    Static(String),
    Invalid,
}

fn csharp_attribute(attribute: Node<'_>, text: &str) -> Option<(String, AttributeRoute)> {
    let name = attribute.child_by_field_name("name")?;
    let name = node_text(name, text)
        .rsplit('.')
        .next()?
        .trim_end_matches("Attribute")
        .to_owned();
    let argument_list = named_children(attribute)
        .into_iter()
        .find(|child| child.kind() == "attribute_argument_list");
    let route = match argument_list {
        None => AttributeRoute::Missing,
        Some(arguments) => {
            let args = named_children(arguments);
            if args.len() != 1 {
                AttributeRoute::Invalid
            } else if let Some(expression) = args[0].named_child(0)
                && let Some(route) = csharp_literal(expression, text)
            {
                AttributeRoute::Static(route)
            } else {
                AttributeRoute::Invalid
            }
        }
    };
    Some((name, route))
}

fn controller_method(attribute_name: &str) -> Option<&'static str> {
    match attribute_name {
        "HttpGet" => Some("GET"),
        "HttpPost" => Some("POST"),
        "HttpPut" => Some("PUT"),
        "HttpPatch" => Some("PATCH"),
        "HttpDelete" => Some("DELETE"),
        "HttpHead" => Some("HEAD"),
        "HttpOptions" => Some("OPTIONS"),
        _ => None,
    }
}

pub(super) fn csharp_argument_value(arguments: Node<'_>, index: usize) -> Option<Node<'_>> {
    let argument = arguments.named_child(index)?;
    if argument.kind() == "argument" {
        argument.named_child(0)
    } else {
        Some(argument)
    }
}

fn csharp_literal(node: Node<'_>, text: &str) -> Option<String> {
    if node.kind() != "string_literal" {
        return None;
    }
    let raw = node_text(node, text);
    if raw.starts_with("@\"") || raw.starts_with("\"\"") || raw.contains('\\') {
        return None;
    }
    Some(string_contents(raw))
}

pub(super) fn named_children(node: Node<'_>) -> Vec<Node<'_>> {
    (0..node.named_child_count())
        .filter_map(|index| node.named_child(index))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(path: &str, language: SourceLanguage, text: &str) -> Source {
        Source {
            path: path.to_owned(),
            hash: String::new(),
            language,
            text: text.to_owned(),
        }
    }

    #[test]
    fn literal_fetch_and_axios_calls_match_minimal_api_without_persisting_urls() {
        let sources = [
            source(
                "web/client.ts",
                SourceLanguage::TypeScript,
                "fetch('/api/orders?view=private'); axios.post('/api/orders/submit');",
            ),
            source(
                "api/Program.cs",
                SourceLanguage::CSharp,
                "app.MapGet(\"/api/orders\", () => Results.Ok());\napp.MapPost(\"/api/orders/submit\", () => Results.Ok());",
            ),
        ];
        let mut data = GraphBuild::default();
        connect(&sources, &mut data).unwrap();

        assert_eq!(data.edges.len(), 2);
        assert!(data.edges.iter().all(|edge| edge.kind == "calls_api"));
        assert!(data.edges.iter().any(|edge| edge.symbol == "api_get"));
        assert!(data.edges.iter().any(|edge| edge.symbol == "api_post"));
        assert!(data.edges.iter().all(|edge| {
            !edge.symbol.contains("/api/")
                && !edge.symbol.contains("private")
                && !edge.evidence.contains("/api/")
                && !edge.evidence.contains("private")
        }));
    }

    #[test]
    fn controller_route_attributes_match_literal_calls() {
        let sources = [
            source(
                "web/page.vue",
                SourceLanguage::Vue,
                "<script setup>\nfetch('/api/orders');\n</script>",
            ),
            source(
                "api/OrdersController.cs",
                SourceLanguage::CSharp,
                "[Route(\"api/orders\")]\npublic class OrdersController { [HttpGet] public object List() => null; }",
            ),
        ];
        let mut data = GraphBuild::default();
        connect(&sources, &mut data).unwrap();

        assert_eq!(data.edges.len(), 1);
        assert_eq!(
            data.edges.iter().next().unwrap().dst,
            "api/OrdersController.cs"
        );
    }

    #[test]
    fn dynamic_and_ambiguous_paths_do_not_create_edges() {
        let sources = [
            source(
                "web/client.js",
                SourceLanguage::JavaScript,
                "fetch(`/api/orders/${id}`); fetch(path); fetch('/api/health');",
            ),
            source(
                "api/A.cs",
                SourceLanguage::CSharp,
                "app.MapGet(\"/api/health\", () => 1);",
            ),
            source(
                "api/B.cs",
                SourceLanguage::CSharp,
                "app.MapGet(\"/api/health\", () => 2);",
            ),
        ];
        let mut data = GraphBuild::default();
        connect(&sources, &mut data).unwrap();

        assert!(data.edges.is_empty());
        assert_eq!(data.unresolved, 1);
    }

    #[test]
    fn dynamic_server_routes_are_not_indexed() {
        let sources = [
            source(
                "web/client.ts",
                SourceLanguage::TypeScript,
                "fetch('/api/orders/42');",
            ),
            source(
                "api/Program.cs",
                SourceLanguage::CSharp,
                "app.MapGet(\"/api/orders/{id}\", (int id) => id);",
            ),
        ];
        let mut data = GraphBuild::default();
        connect(&sources, &mut data).unwrap();
        assert!(data.edges.is_empty());
    }
    #[test]
    fn methods_and_controller_prefixes_must_match() {
        let sources = [
            source(
                "client.tsx",
                SourceLanguage::Tsx,
                r#"fetch('/api/catalog/items?x=1',{method:'POST'});
                fetch('/api/catalog/items');
                axios.request({url:'/api/catalog/items',method:'post'});
                fetch('/api/catalog/items',{method:verb});
                axios.get('/api/catalog/items',{baseURL:external});
                axios({url:'/api/catalog/items',method:'post',...overrides});"#,
            ),
            source(
                "Catalog.cs",
                SourceLanguage::CSharp,
                r#"[Route("api/[controller]")] public class CatalogController {
                        [HttpPost("items")] public void Save() {}
                    }"#,
            ),
        ];
        let mut data = GraphBuild::default();
        connect(&sources, &mut data).unwrap();
        assert_eq!(data.edges.len(), 2);
        assert!(data.edges.iter().all(|edge| edge.symbol == "api_post"));
    }
}
