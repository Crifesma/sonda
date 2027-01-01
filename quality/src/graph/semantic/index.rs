use oxc_semantic::Semantic;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Serialize, Deserialize)]
pub(super) struct Index {
    pub(super) modules: super::modules::Facts,
    pub(super) candidates: Vec<Candidate>,
    pub(super) bindings: Vec<Binding>,
    pub(super) references: usize,
    pub(super) parents: Vec<Option<u32>>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct Binding {
    pub(super) name: String,
    pub(super) kind: String,
    pub(super) scope: u32,
    pub(super) offset: u32,
    pub(super) uses: Vec<Usage>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct Usage {
    pub(super) scope: u32,
    pub(super) offset: u32,
    pub(super) read: bool,
    pub(super) write: bool,
    pub(super) type_only: bool,
    pub(super) role: String,
    pub(super) owner: Option<u32>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct Candidate {
    pub(super) rule: String,
    pub(super) offset: u32,
}
impl Index {
    pub(super) fn collect(model: &Semantic<'_>) -> Self {
        let scopes = model.scoping();
        let parents = scopes
            .scope_descendants_from_root()
            .map(|id| {
                scopes
                    .scope_parent_id(id)
                    .map(|parent| parent.index() as u32)
            })
            .collect();
        let mut candidates = scopes
            .symbol_ids()
            .filter_map(|id| {
                let rule = super::unused::candidate(model, id)?;
                Some(Candidate {
                    rule: rule.into(),
                    offset: scopes.symbol_span(id).start,
                })
            })
            .collect();
        super::review::inspect(model, &mut candidates);
        let bindings = scopes
            .symbol_ids()
            .map(|id| {
                let flags = scopes.symbol_flags(id);
                let kind = if flags.is_import() || flags.is_type_import() {
                    "import"
                } else if flags.is_function() {
                    "function"
                } else if flags.is_class() {
                    "class"
                } else if flags.is_variable() {
                    "variable"
                } else {
                    "other"
                };
                let uses = model
                    .symbol_references(id)
                    .map(|r| super::refs::usage(model, r))
                    .collect();
                Binding {
                    name: scopes.symbol_name(id).to_owned(),
                    kind: kind.to_owned(),
                    scope: scopes.symbol_scope_id(id).index() as u32,
                    offset: scopes.symbol_span(id).start,
                    uses,
                }
            })
            .collect();
        Self {
            modules: Default::default(),
            candidates,
            bindings,
            parents,
            references: scopes.references_len(),
        }
    }

    pub(super) fn schema(conn: &Connection) -> rusqlite::Result<()> {
        conn.execute_batch("CREATE TABLE web_candidates(path TEXT,byte INTEGER,rule TEXT);
        CREATE TABLE web_refs(path TEXT,target INTEGER,owner INTEGER,scope INTEGER,byte INTEGER,role TEXT);
        CREATE TABLE web_scopes(path TEXT,scope INTEGER,parent INTEGER,PRIMARY KEY(path,scope)) WITHOUT ROWID;
        CREATE TABLE web_bindings(path TEXT,id INTEGER,name TEXT,kind TEXT,scope INTEGER,byte INTEGER,uses INTEGER,PRIMARY KEY(path,id)) WITHOUT ROWID;")
    }

    pub(super) fn insert(&self, conn: &Connection, path: &str) -> rusqlite::Result<()> {
        let mut candidates = conn.prepare_cached("INSERT INTO web_candidates VALUES(?,?,?)")?;
        for c in &self.candidates {
            candidates.execute(params![path, c.offset, c.rule])?;
        }
        let mut refs = conn.prepare_cached("INSERT INTO web_refs VALUES(?,?,?,?,?,?)")?;
        let mut scopes = conn.prepare_cached("INSERT INTO web_scopes VALUES(?,?,?)")?;
        let mut bindings = conn.prepare_cached("INSERT INTO web_bindings VALUES(?,?,?,?,?,?,?)")?;
        for (id, parent) in self.parents.iter().enumerate() {
            scopes.execute(params![path, id as i64, parent])?;
        }
        for (id, b) in self.bindings.iter().enumerate() {
            for r in &b.uses {
                refs.execute(params![path, id as i64, r.owner, r.scope, r.offset, r.role])?;
            }
            bindings.execute(params![
                path,
                id as i64,
                b.name,
                b.kind,
                b.scope,
                b.offset,
                b.uses.len() as i64
            ])?;
        }
        Ok(())
    }
}

#[test]
fn shadowed_names_remain_distinct() {
    let index = super::analyze("a.ts", "let x=0;function f(x:number){return x;} x=2;").unwrap();
    let named: Vec<_> = index.bindings.iter().filter(|b| b.name == "x").collect();
    assert_eq!(named.len(), 2);
    assert_ne!(named[0].scope, named[1].scope);
    assert!(named[0].uses[0].write);
    assert!(named[1].uses[0].read);
    assert_eq!(index.parents[named[1].scope as usize], Some(named[0].scope));
}
