//! What changed between two versions, in terms a reader recognises.
use crate::describe;
use crate::walk;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use traddy_domain::*;

type Fields = BTreeMap<String, String>;

struct Node {
    text: String,
    kind: String,
    group: Option<String>,
    fields: Fields,
}

pub fn diff(before: &StrategySpec, after: &StrategySpec) -> Vec<SpecChange> {
    let mut out = Vec::new();
    compare(&settings(before), &settings(after), &mut out);
    let (a, b) = (rules(before), rules(after));
    for (id, old) in &a {
        let path = format!("rule {id}");
        match b.get(id) {
            None => out.push(SpecChange { path, before: Some(old.text.clone()), after: None }),
            Some(new) if new.kind != old.kind => {
                out.push(SpecChange { path, before: Some(old.text.clone()), after: Some(new.text.clone()) });
            }
            Some(new) => {
                compare(&old.fields, &new.fields, &mut out);
                if old.group != new.group {
                    let name = |g: &Option<String>| Some(g.clone().unwrap_or_else(|| "top".into()));
                    out.push(SpecChange { path: format!("{path}.group"), before: name(&old.group), after: name(&new.group) });
                }
            }
        }
    }
    for (id, new) in b.iter().filter(|(id, _)| !a.contains_key(*id)) {
        out.push(SpecChange { path: format!("rule {id}"), before: None, after: Some(new.text.clone()) });
    }
    out
}

fn compare(a: &Fields, b: &Fields, out: &mut Vec<SpecChange>) {
    let mut paths: Vec<&String> = a.keys().chain(b.keys()).collect();
    paths.sort();
    paths.dedup();
    for p in paths {
        let (x, y) = (a.get(p), b.get(p));
        if x != y {
            out.push(SpecChange { path: p.clone(), before: x.cloned(), after: y.cloned() });
        }
    }
}

fn settings(s: &StrategySpec) -> Fields {
    let mut f = Fields::new();
    let mut put = |path: &str, v: Value| flatten(path, &v, &mut f);
    put("name", json(&s.name));
    put("description", json(&s.description));
    put("notes", json(&s.notes));
    put("side", json(&s.side));
    put("base_tf", json(&s.base_tf));
    put("entry", json(&s.entry));
    put("stop", json(&s.stop));
    put("target", json(&s.target));
    put("management", json(&s.management));
    put("risk_pct", json(&s.risk_pct));
    f
}

fn rules(s: &StrategySpec) -> BTreeMap<String, Node> {
    let mut out = BTreeMap::new();
    walk::each(&s.entry_when, &mut |r, _, parent| {
        let mut v = json(&r.when);
        let mut kind = String::new();
        if let Value::Object(m) = &mut v {
            kind = m.remove("type").and_then(|t| t.as_str().map(String::from)).unwrap_or_default();
            // Members of a group are compared on their own.
            m.remove("rules");
            m.remove("rule");
        }
        let mut fields = Fields::new();
        let path = format!("rule {}", r.id);
        flatten(&path, &v, &mut fields);
        flatten(&format!("{path}.cite"), &json(&r.cite), &mut fields);
        flatten(&format!("{path}.note"), &json(&r.note), &mut fields);
        // A repeated id is a validation error; the first one stands for it here.
        out.entry(r.id.clone()).or_insert(Node { text: describe::describe(&r.when), kind, group: parent.map(String::from), fields });
    });
    out
}

fn json<T: Serialize>(x: &T) -> Value {
    serde_json::to_value(x).unwrap_or(Value::Null)
}

fn flatten(path: &str, v: &Value, out: &mut Fields) {
    let text = match v {
        Value::Null => return,
        Value::Object(m) => {
            for (k, x) in m {
                flatten(&format!("{path}.{k}"), x, out);
            }
            return;
        }
        Value::Array(items) => items.iter().map(plain).collect::<Vec<_>>().join(", "),
        other => plain(other),
    };
    out.insert(path.into(), text);
}

fn plain(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        // 2, not 2.0.
        Value::Number(n) => n.as_f64().map_or_else(|| n.to_string(), describe::num),
        other => other.to_string(),
    }
}
