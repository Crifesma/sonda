use crate::{dispatch::Hit, matcher, protocol};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use tree_sitter::Node;

#[derive(Copy, Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Operator {
    StringLiteral,
    FunctionCall,
    MethodCall,
    Import,
    Attribute,
    Configuration,
    AstPattern,
    DataFlow,
}

impl Operator {
    pub fn label(self) -> &'static str {
        match self {
            Self::StringLiteral => "string_literal",
            Self::FunctionCall => "function_call",
            Self::MethodCall => "method_call",
            Self::Import => "import",
            Self::Attribute => "attribute",
            Self::Configuration => "configuration",
            Self::AstPattern => "ast_pattern",
            Self::DataFlow => "data_flow",
        }
    }
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Pattern {
    pub id: String,
    pub operator: Operator,
    pub target: String,
    pub qualifier: Option<String>,
}

fn bounded(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= 256 && !value.chars().any(char::is_control)
}

impl Pattern {
    pub fn validate(&self) -> Result<()> {
        use Operator::*;
        ensure!(bounded(&self.target), "Objetivo inválido");
        let required = matches!(self.operator, Configuration | AstPattern | DataFlow);
        ensure!(
            self.qualifier.is_some() == required,
            "Calificador ausente o inesperado"
        );
        if let Some(q) = &self.qualifier {
            ensure!(bounded(q), "Calificador inválido");
            if self.operator == AstPattern {
                ensure!(
                    ["a.js", "a.ts", "a.tsx"]
                        .iter()
                        .filter_map(|p| protocol::grammar(p))
                        .any(|l| l.id_for_node_kind(q, true) != 0
                            && l.node_kind_is_named(l.id_for_node_kind(q, true))),
                    "Tipo de nodo desconocido"
                );
            }
        }
        Ok(())
    }
    pub fn fingerprint(&self) -> String {
        crate::graph::hex_digest(&serde_json::to_vec(self).expect("serializable pattern"))
    }
}

// A name immediately followed by a quote is not a bare callee.
// Keep whitespace, comments, optional chaining, TS type arguments and Unicode.
fn candidate(rule: &Pattern, source: &[u8]) -> bool {
    let target = rule.target.as_bytes();
    let calls = matches!(
        rule.operator,
        Operator::FunctionCall | Operator::MethodCall | Operator::DataFlow
    );
    if !calls {
        return memchr::memmem::find(source, target).is_some();
    }
    memchr::memmem::find_iter(source, target)
        .any(|start| !matches!(source.get(start + target.len()), Some(b'"' | b'\'')))
}

pub fn select<'a>(patterns: &'a [Pattern], source: &str) -> Vec<&'a Pattern> {
    patterns
        .iter()
        .filter(|rule| candidate(rule, source.as_bytes()))
        .collect()
}

pub fn collect<'a>(root: Node<'_>, source: &str, active: &[&'a Pattern], hits: &mut Vec<Hit<'a>>) {
    if active.is_empty() {
        return;
    }
    let mut cursor = root.walk();
    loop {
        let node = cursor.node();
        if node.is_named() {
            for rule in active.iter().filter(|r| matcher::matches(node, source, r)) {
                let point = node.start_position();
                hits.push(Hit {
                    line: point.row + 1,
                    column: point.column + 1,
                    scheme: "",
                    rule: &rule.id,
                    pattern: Some(rule),
                });
            }
        }
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{dispatch::Engine, hotspots, rules};
    use serde_json::json;
    use std::fs;

    const PACK: &str = include_str!("../rules/web-expanded.yaml");
    fn load(input: &str) -> Result<Engine> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("rules.yaml");
        fs::write(&file, input)?;
        rules::run(dir.path(), rules::Action::Install { file: file.clone() })?;
        fs::remove_file(file)?;
        rules::run(dir.path(), rules::Action::List)?;
        Ok(Engine::Declarative(rules::load(dir.path())?))
    }

    #[test]
    fn matches_all_operators_in_one_tree() -> Result<()> {
        let scanner = load(PACK)?;
        let input = r#"import client from "legacy-sdk";
const mode = `legacy-mode`;
alert('x'); navigator.clipboard.writeText(value);
const view = <input autoFocus />;
const options = { "verboseLogging": true };
debugger;
renderSummary(other, readDraft());
const site = 'http://example.invalid';"#;
        let hits = scanner.detect("a.tsx", input)?;
        let actual = hits
            .iter()
            .map(|h| (h.rule, h.line, h.column))
            .collect::<Vec<_>>();
        assert_eq!(
            actual,
            [
                ("policy/deprecated-module", 1, 1),
                ("policy/legacy-mode", 2, 14),
                ("policy/dialog", 3, 1),
                ("policy/clipboard", 3, 13),
                ("policy/focus", 4, 21),
                ("policy/verbose", 5, 19),
                ("policy/debugger", 6, 1),
                ("policy/format", 7, 1),
                ("web/cleartext-protocol", 8, 15)
            ]
        );
        let decorated = scanner.detect("b.ts", "@autoFocus() class Control {}")?;
        assert_eq!(decorated[0].rule, "policy/focus");
        Ok(())
    }

    #[test]
    fn rejects_similar_text_or_indirect_flows() -> Result<()> {
        let scanner = load(PACK)?;
        let input = r#"// alert('legacy-mode'); debugger;
const label="alert()"; api.alert(); writeText('text');
const opt={verboseLogging:false,autoFocus:true};
const field=<input placeholder="autoFocus"/>;
const reused=readDraft(); renderSummary(reused); renderSummary(convert(readDraft()));
const pkg=import("legacy-sdk"); const tpl=`legacy-mode${other}`;"#;
        assert!(scanner.detect("a.tsx", input)?.is_empty());
        assert!(scanner.detect("a.js", "const title='quiet'")?.is_empty());
        Ok(())
    }

    #[test]
    fn refuses_ambiguous_patterns() {
        for (from, to) in [
            ("debugger_statement", "not_a_real_node_kind"),
            ("qualifier: readDraft", "extra: broken"),
            ("policy/dialog", "policy/clipboard"),
            ("policy/dialog", "web/cleartext-protocol"),
            ("target: alert", "target: ''"),
            ("target: alert", "target: alert, qualifier: invalid"),
            (", qualifier: readDraft", ""),
        ] {
            assert!(load(&PACK.replace(from, to)).is_err(), "{from}");
        }
    }

    #[test]
    fn report_is_private_and_definition_bound() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        let text = "const mode='legacy-mode';";
        fs::write(root.join("a.ts"), text)?;
        let mut report = json!({"files":[{"path":"a.ts","sha256":crate::graph::hex_digest(text.as_bytes())}],"warnings":[]});
        let input = PACK.replace("policy/legacy-mode", "policy/mode");
        hotspots::scan(&root, &mut report, &load(&input)?)?;
        let id = report["hotspots"][0]["id"].clone();
        assert!(id.is_string());
        assert!(hotspots::render(&report)?.contains("string"));
        assert!(!report.to_string().contains("legacy-mode"));
        let changed = input.replace(
            "operator: string_literal, target: legacy-mode",
            "operator: ast_pattern, target: \"'legacy-mode'\", qualifier: string",
        );
        hotspots::scan(&root, &mut report, &load(&changed)?)?;
        assert!(report["hotspots"][0]["id"].is_string());
        assert_ne!(id, report["hotspots"][0]["id"]);
        Ok(())
    }
    #[test]
    fn prefilter_does_not_confuse_labels_with_calls() -> Result<()> {
        let scanner = load(PACK)?;
        let Engine::Declarative(table) = &scanner else {
            unreachable!()
        };
        assert!(
            select(
                &table.patterns,
                r#"<div role="alert" />; const x = 'alert'"#
            )
            .is_empty()
        );
        for code in [
            "alert /* x */ (1)",
            "alert<string>('ok')",
            "alert?.('ok')",
            "let x = 'alert'; alert('ok')",
        ] {
            assert_eq!(scanner.detect("a.ts", code)?.len(), 1, "{code}");
        }
        Ok(())
    }
}
