//! Static relationships, not proof of runtime execution.
use super::{Edge, GraphBuild, Source, api, node_text, push_named_children};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};
use tree_sitter::Node;

pub(super) fn connect(data: &mut GraphBuild) {
    let components = data
        .edges
        .iter()
        .filter(|e| e.kind == "uses_component")
        .map(|e| e.src.as_str())
        .collect::<HashSet<_>>();
    let services = data
        .edges
        .iter()
        .filter(|e| {
            e.kind == "imports"
                && e.src != e.dst
                && components.contains(e.src.as_str())
                && is_service_path(&e.dst)
        })
        .map(|e| Edge {
            kind: "uses_service".into(),
            evidence: "static service import from component".into(),
            ..e.clone()
        })
        .collect::<Vec<_>>();
    data.edges.extend(services);
    let mut targets = HashMap::new();
    for decl in &data.types {
        targets
            .entry(decl.name.as_str())
            .and_modify(|v| *v = None)
            .or_insert(Some(&decl.path));
    }
    let dtos = data
        .dto_uses
        .drain(..)
        .map(|item| (item, "uses_dto", "HTTP signature, unique local DTO name"));
    let dependencies = data.dependencies.drain(..).map(|item| {
        (
            item,
            "requires_type",
            "HTTP class constructor, unique local type name",
        )
    });
    for ((src, symbol, line), kind, evidence) in dtos.chain(dependencies) {
        match targets.get(symbol.as_str()) {
            Some(Some(dst)) if src != **dst => {
                data.edges.insert(Edge {
                    src,
                    dst: (*dst).clone(),
                    symbol,
                    line,
                    kind: kind.into(),
                    evidence: evidence.into(),
                });
            }
            Some(None) => data.unresolved += 1,
            _ => (),
        }
    }
}

pub(super) fn constructor_types(source: &Source, class: Node<'_>, data: &mut GraphBuild) {
    let Some(body) = class.child_by_field_name("body") else {
        return;
    };
    let children = api::named_children(body);
    if !children
        .iter()
        .any(|n| n.kind() == "method_declaration" && api::http_action(*n, &source.text))
    {
        return;
    }
    let constructors = children
        .into_iter()
        .filter(|n| n.kind() == "constructor_declaration");
    for owner in constructors.chain(std::iter::once(class)) {
        for params in api::named_children(owner)
            .into_iter()
            .filter(|n| n.kind() == "parameter_list")
        {
            for param in api::named_children(params) {
                if let Some(ty) = param
                    .child_by_field_name("type")
                    .filter(|t| t.kind() == "identifier")
                {
                    data.dependencies.push((
                        source.path.clone(),
                        node_text(ty, &source.text),
                        ty.start_position().row + 1,
                    ));
                }
            }
        }
    }
}

pub(super) fn signature(source: &Source, node: Node<'_>, data: &mut GraphBuild) {
    let signature = match node.kind() {
        "method_declaration" if api::http_action(node, &source.text) => node,
        "invocation_expression" if api::minimal_route(source, node) => {
            let Some(lambda) = node
                .child_by_field_name("arguments")
                .and_then(|a| api::csharp_argument_value(a, 1))
                .filter(|n| n.kind() == "lambda_expression")
            else {
                return;
            };
            lambda
        }
        _ => return,
    };
    if let Some(ret) = signature.child_by_field_name("returns") {
        record(source, ret, data);
    }
    if let Some(params) = signature.child_by_field_name("parameters") {
        for param in api::named_children(params) {
            if let Some(ty) = param.child_by_field_name("type") {
                record(source, ty, data);
            }
        }
    }
}
fn record(source: &Source, ty: Node<'_>, data: &mut GraphBuild) {
    let mut stack = vec![ty];
    while let Some(n) = stack.pop() {
        if matches!(n.kind(), "qualified_name" | "alias_qualified_name") {
            continue;
        }
        if n.kind() == "identifier" {
            let name = node_text(n, &source.text);
            if name.to_ascii_lowercase().ends_with("dto") {
                data.dto_uses
                    .push((source.path.clone(), name, n.start_position().row + 1));
            }
        }
        push_named_children(n, &mut stack);
    }
}
fn is_service_path(path: &str) -> bool {
    let path = Path::new(path);
    let has_service_directory = path.components().any(|part| {
        part.as_os_str().to_str().is_some_and(|name| {
            matches!(name.to_ascii_lowercase().as_str(), "service" | "services")
        })
    });
    let stem = path
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    has_service_directory
        || stem == "service"
        || stem == "services"
        || stem.ends_with("service")
        || stem.ends_with("services")
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::SourceLanguage;

    fn source(path: &str, language: SourceLanguage, text: &str) -> Source {
        Source {
            path: path.to_owned(),
            hash: String::new(),
            language,
            text: text.to_owned(),
        }
    }

    fn collected_data(sources: &[Source]) -> GraphBuild {
        let analyzed = sources
            .iter()
            .map(|source| source.path.clone())
            .collect::<HashSet<_>>();
        let mut data = GraphBuild::default();
        for source in sources {
            super::super::collect_source(source, &analyzed, &mut data).unwrap();
        }
        data
    }

    #[test]
    fn links_component_to_uniquely_resolved_local_service_import() {
        let sources = [
            source(
                "web/Page.tsx",
                SourceLanguage::Tsx,
                "import Panel from './Panel';\nimport { loadOrders } from '../services/orders';\nexport const Page = () => <Panel />;",
            ),
            source(
                "web/Panel.tsx",
                SourceLanguage::Tsx,
                "export default function Panel() { return null; }",
            ),
            source(
                "services/orders.ts",
                SourceLanguage::TypeScript,
                "export function loadOrders() {}",
            ),
        ];
        let mut data = collected_data(&sources);
        connect(&mut data);

        assert!(data.edges.iter().any(|edge| {
            edge.src == "web/Page.tsx"
                && edge.dst == "services/orders.ts"
                && edge.kind == "uses_service"
                && edge.line == 2
        }));
    }

    #[test]
    fn does_not_link_noncomponents_nonservice_targets_or_ambiguous_imports() {
        let sources = [
            source(
                "web/Utility.ts",
                SourceLanguage::TypeScript,
                "import { loadOrders } from '../services/orders'; export { loadOrders };",
            ),
            source(
                "web/Page.tsx",
                SourceLanguage::Tsx,
                "import Panel from './Panel'; import { helper } from '../lib/orders'; export const Page = () => <Panel />;",
            ),
            source(
                "web/Ambiguous.tsx",
                SourceLanguage::Tsx,
                "import Panel from './Panel'; import { loadOrders } from '../services/orders'; export const Page = () => <Panel />;",
            ),
            source(
                "web/Panel.tsx",
                SourceLanguage::Tsx,
                "export default function Panel() {}",
            ),
            source(
                "services/orders.ts",
                SourceLanguage::TypeScript,
                "export function loadOrders() {}",
            ),
            source(
                "services/orders.tsx",
                SourceLanguage::Tsx,
                "export function loadOrders() {}",
            ),
            source(
                "lib/orders.ts",
                SourceLanguage::TypeScript,
                "export function helper() {}",
            ),
        ];
        let mut data = collected_data(&sources);
        connect(&mut data);

        assert!(!data.edges.iter().any(|edge| edge.kind == "uses_service"));
    }

    #[test]
    fn links_controller_endpoint_signatures_to_unique_dto_files() {
        let sources = [
            source(
                "api/OrdersController.cs",
                SourceLanguage::CSharp,
                "using N;\npublic class OrdersController {\n [HttpPost]\n public ActionResult<OrderDto> Create(OrderRequestDto request) => null;\n}",
            ),
            source(
                "api/Contracts.cs",
                SourceLanguage::CSharp,
                "public record OrderDto(string Id);\npublic class OrderRequestDto {}",
            ),
        ];
        let mut data = collected_data(&sources);
        connect(&mut data);
        let links = data
            .edges
            .iter()
            .filter(|edge| edge.kind == "uses_dto")
            .collect::<Vec<_>>();

        assert_eq!(links.len(), 2);
        assert!(links.iter().all(|edge| {
            edge.src == "api/OrdersController.cs" && edge.dst == "api/Contracts.cs"
        }));
    }

    #[test]
    fn links_minimal_endpoint_lambda_dto_and_rejects_ambiguous_dto_files() {
        let sources = [
            source(
                "api/Program.cs",
                SourceLanguage::CSharp,
                "app.MapPost(\"/orders\", (OrderDto request) => Results.Ok());",
            ),
            source(
                "api/OrderDto.cs",
                SourceLanguage::CSharp,
                "public record OrderDto;",
            ),
            source(
                "api/OtherOrderDto.cs",
                SourceLanguage::CSharp,
                "public record OrderDto;",
            ),
        ];
        let mut data = collected_data(&sources);
        connect(&mut data);

        assert!(!data.edges.iter().any(|edge| edge.kind == "uses_dto"));
        assert_eq!(data.unresolved, 1);
    }

    #[test]
    fn ignores_dto_mentions_outside_http_endpoint_signatures() {
        let sources = [
            source(
                "api/OrdersController.cs",
                SourceLanguage::CSharp,
                "public class OrdersController { public OrderDto Helper(OrderDto value) => value; }",
            ),
            source(
                "api/OrderDto.cs",
                SourceLanguage::CSharp,
                "public record OrderDto;",
            ),
        ];
        let mut data = collected_data(&sources);
        connect(&mut data);
        assert!(!data.edges.iter().any(|edge| edge.kind == "uses_dto"));
    }

    #[test]
    fn follows_ui_to_endpoint_and_unique_constructor_type() {
        let mut files = vec![
            source(
                "Page.tsx",
                SourceLanguage::Tsx,
                "import {load} from './service'; export const Page=()=> <div>{load()}</div>;",
            ),
            source(
                "service.ts",
                SourceLanguage::TypeScript,
                "export function load(){return fetch('/orders');}",
            ),
            source(
                "Orders.cs",
                SourceLanguage::CSharp,
                r#"public class OrdersController { public OrdersController(OrderService svc){} [HttpGet("/orders")] public string Get() => "ok"; }"#,
            ),
            source(
                "Service.cs",
                SourceLanguage::CSharp,
                "public class OrderService {}",
            ),
        ];
        let mut data = collected_data(&files);
        api::connect(&files, &mut data).unwrap();
        connect(&mut data);
        for (src, dst, kind) in [
            ("Page.tsx", "service.ts", "imports"),
            ("service.ts", "Orders.cs", "calls_api"),
            ("Orders.cs", "Service.cs", "requires_type"),
        ] {
            assert!(
                data.edges
                    .iter()
                    .any(|e| e.src == src && e.dst == dst && e.kind == kind),
                "{kind}"
            );
        }
        files.push(source(
            "Other.cs",
            SourceLanguage::CSharp,
            "namespace Other {public class OrderService {}}",
        ));
        let mut ambiguous = collected_data(&files);
        connect(&mut ambiguous);
        assert!(!ambiguous.edges.iter().any(|e| e.kind == "requires_type"));
    }
}
