use regex::{Captures, Regex};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

pub type Vars = HashMap<String, String>;

static TOKEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{\{\s*([$\w.-]+)\s*\}\}").unwrap());
static INDEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[(\d+)\]").unwrap());

fn built_in(name: &str) -> Option<String> {
    match name {
        "$uuid" => Some(uuid::Uuid::new_v4().to_string()),
        "$timestamp" => Some(SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis().to_string()),
        "$randomInt" => Some(fastrand::u32(0..1_000_000).to_string()),
        _ => None,
    }
}

/// Replaces `{{name}}` with a value. Fails when the name is unknown.
pub fn render(text: &str, vars: &Vars) -> Result<String, String> {
    let mut unknown = None;
    let filled = TOKEN.replace_all(text, |found: &Captures| {
        let name = &found[1];
        vars.get(name).cloned().or_else(|| built_in(name)).unwrap_or_else(|| {
            unknown.get_or_insert_with(|| name.to_string());
            String::new()
        })
    });
    let filled = filled.into_owned();
    match unknown {
        Some(name) => Err(format!("Undefined variable {{{{{name}}}}}")),
        None => Ok(filled),
    }
}

pub fn json_path<'a>(data: &'a Value, path: &str) -> Option<&'a Value> {
    let path = INDEX.replace_all(path.trim_start_matches('$'), ".$1");
    path.split('.').filter(|key| !key.is_empty()).try_fold(data, |value, key| match value {
        Value::Array(items) => items.get(key.parse::<usize>().ok()?),
        Value::Object(map) => map.get(key),
        _ => None,
    })
}

/// Where a value saved from a reply comes from.
#[derive(Debug, Clone)]
pub enum Source {
    Json(String),
    Header(String),
    Pattern(Regex),
}

pub fn extract(name: &str, source: &Source, body: &str, headers: &reqwest::header::HeaderMap) -> Result<String, String> {
    let missing = || format!("Could not find {{{{{name}}}}} in the response");
    match source {
        Source::Header(key) => {
            headers.get(key).map(|v| String::from_utf8_lossy(v.as_bytes()).into_owned()).ok_or_else(missing)
        }
        Source::Pattern(pattern) => {
            let found = pattern.captures(body).ok_or_else(missing)?;
            Ok(found.get(1).or_else(|| found.get(0)).map(|m| m.as_str().to_string()).unwrap_or_default())
        }
        Source::Json(path) => {
            let data: Value = serde_json::from_str(body)
                .map_err(|_| format!("Could not read {{{{{name}}}}}: the response is not JSON"))?;
            match json_path(&data, path) {
                None | Some(Value::Null) => Err(missing()),
                Some(Value::String(text)) => Ok(text.clone()),
                Some(other) => Ok(other.to_string()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_in_values_and_rejects_unknown_names() {
        let vars = Vars::from([("a".into(), "1".into()), ("b".into(), "{{a}}".into())]);
        assert_eq!(render("{{a}}/{{ b }}", &vars).unwrap(), "1/{{a}}");
        assert_eq!(render("{{$uuid}}", &vars).unwrap().len(), 36);
        assert_eq!(render("{{nope}}", &vars).unwrap_err(), "Undefined variable {{nope}}");
    }

    #[test]
    fn reads_json_headers_and_patterns() {
        let body = r#"{"a":[{"id":0}],"none":null}"#;
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert("x-id", "h".parse().unwrap());
        let get = |source| extract("v", &source, body, &headers);
        assert_eq!(get(Source::Json("a[0].id".into())).unwrap(), "0");
        assert_eq!(get(Source::Json("$.a.0.id".into())).unwrap(), "0");
        assert_eq!(get(Source::Header("X-Id".into())).unwrap(), "h");
        assert_eq!(get(Source::Pattern(Regex::new(r#""id":(\d+)"#).unwrap())).unwrap(), "0");
        assert!(get(Source::Json("a[1].id".into())).is_err());
        assert!(get(Source::Json("none".into())).is_err());
    }
}
