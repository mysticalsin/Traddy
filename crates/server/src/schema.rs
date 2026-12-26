//! Checks a value against the part of JSON Schema that the tool definitions use, so what is published and what is
//! enforced cannot differ.
use serde_json::Value;
use traddy_domain::{ApiError, ApiResult};

pub fn check(schema: &Value, value: &Value, name: &str) -> ApiResult<()> {
    let bad = |what: String| Err(ApiError::invalid(format!("\"{name}\" {what}.")));
    let limit = |key: &str| schema[key].as_f64();
    match schema["type"].as_str() {
        Some("object") => {
            let Some(map) = value.as_object() else { return bad("must be an object".into()) };
            let known = schema["properties"].as_object();
            for (k, v) in map {
                match known.and_then(|p| p.get(k)) {
                    Some(s) => check(s, v, k)?,
                    None => {
                        let names: Vec<&str> = known.map(|p| p.keys().map(String::as_str).collect()).unwrap_or_default();
                        return Err(ApiError::invalid(format!("There is no argument called \"{}\".", clip(k))).hint(format!("The arguments are: {}.", names.join(", "))));
                    }
                }
            }
            for k in schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                if !map.contains_key(k) {
                    return Err(ApiError::invalid(format!("The argument \"{k}\" is missing.")));
                }
            }
        }
        Some("array") => {
            let Some(list) = value.as_array() else { return bad("must be a list".into()) };
            if limit("maxItems").is_some_and(|m| list.len() as f64 > m) {
                return bad(format!("may have at most {} entries", schema["maxItems"]));
            }
            for v in list {
                check(&schema["items"], v, name)?;
            }
        }
        Some("string") => {
            let Some(text) = value.as_str() else { return bad("must be text".into()) };
            let n = text.trim().chars().count() as f64;
            if limit("minLength").is_some_and(|m| n < m) || limit("maxLength").is_some_and(|m| text.chars().count() as f64 > m) {
                return bad(format!("must have {} to {} characters", schema["minLength"], schema["maxLength"]));
            }
            if text.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
                return bad("contains control characters".into());
            }
            if let Some(allowed) = schema["enum"].as_array()
                && !allowed.contains(value)
            {
                return bad(format!("must be one of {}", allowed.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")));
            }
        }
        Some(kind @ ("integer" | "number")) => {
            let Some(n) = value.as_f64().filter(|_| kind == "number" || value.is_i64()) else {
                return bad(format!("must be a {}", if kind == "integer" { "whole number" } else { "number" }));
            };
            if limit("minimum").is_some_and(|m| n < m) || limit("maximum").is_some_and(|m| n > m) {
                return bad(format!("must be between {} and {}", schema["minimum"], schema["maximum"]));
            }
        }
        _ => return Err(ApiError::internal(format!("The definition of \"{name}\" is incomplete."))),
    }
    Ok(())
}

fn clip(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(40).collect()
}
