//! Hides saved secrets from agents, and puts them back when an agent saves the plan again.
use crate::engine::plan::{Pair, Plan};
use regex::Regex;
use std::sync::LazyLock;

pub const HIDDEN: &str = "••••";
const SECRET_NAMES: [&str; 12] = ["auth", "cookie", "token", "secret", "pass", "pwd", "otp", "key", "credential", "session", "jwt", "signature"];
static REFERENCE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{\{[^{}]*\}\}").expect("a valid pattern"));

fn is_secret(pair: &Pair) -> bool {
    let name = pair.key.to_lowercase();
    if !SECRET_NAMES.iter().any(|word| name.contains(word)) {
        return false;
    }
    // "Bearer {{token}}" only points at a variable, which is hidden itself.
    let rest = REFERENCE.replace_all(&pair.value, "");
    let rest = rest.trim();
    !(rest.is_empty() || (rest.len() < pair.value.trim().len() && ["bearer", "basic", "token"].contains(&rest.to_lowercase().as_str())))
}

fn same(a: &Pair, b: &Pair) -> bool {
    a.key.trim().eq_ignore_ascii_case(b.key.trim())
}

/// The second value under the same name is shown as ••••2, so each can be found again after a move or removal.
fn hide(pairs: &mut [Pair]) {
    for i in 0..pairs.len() {
        if is_secret(&pairs[i]) {
            let nth = pairs[..i].iter().filter(|p| same(p, &pairs[i])).count();
            pairs[i].value = if nth == 0 { HIDDEN.into() } else { format!("{HIDDEN}{}", nth + 1) };
        }
    }
}

pub fn mask(mut plan: Plan) -> Plan {
    hide(&mut plan.variables);
    for step in plan.journeys.iter_mut().flat_map(|j| &mut j.steps) {
        hide(&mut step.headers);
    }
    plan
}

fn restore(new: &mut [Pair], old: &[Pair], place: &str) -> Result<(), String> {
    for pair in new.iter_mut().filter(|p| p.value.contains(HIDDEN)) {
        let nth = match pair.value.strip_prefix(HIDDEN) {
            Some("") => Some(1),
            Some(number) => number.parse::<usize>().ok().filter(|n| *n > 1),
            None => None,
        };
        let stored = nth.and_then(|n| old.iter().filter(|p| same(p, pair)).nth(n - 1)).filter(|p| is_secret(p));
        match stored {
            Some(stored) => pair.value = stored.value.clone(),
            None => return Err(format!("{place} \"{}\" has a hidden value ({HIDDEN}) that isn't saved under that name. Send a real value, or ask the person to fill it in.", pair.key)),
        }
    }
    Ok(())
}

pub fn unmask(plan: &mut Plan, stored: &Plan) -> Result<(), String> {
    restore(&mut plan.variables, &stored.variables, "The variable")?;
    for step in plan.journeys.iter_mut().flat_map(|j| &mut j.steps) {
        let old = stored.journeys.iter().flat_map(|j| &j.steps).find(|s| !s.id.is_empty() && s.id == step.id);
        restore(&mut step.headers, old.map_or(&[], |s| &s.headers), "The header")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hidden(key: &str, value: &str) -> bool {
        is_secret(&Pair { key: key.into(), value: value.into() })
    }

    #[test]
    fn hides_values_with_secret_names_but_not_references() {
        for (key, value) in [("Authorization", "Bearer abc"), ("cookie", "a=1"), ("X-API-Key", "k"), ("DB_PASSWORD", "p"), ("db_pass", "p"), ("token", "{{a}}x"), ("password", "token")] {
            assert!(hidden(key, value), "{key}");
        }
        for (key, value) in [("Accept", "text/html"), ("Authorization", "Bearer {{token}}"), ("token", ""), ("base_url", "http://localhost")] {
            assert!(!hidden(key, value), "{key}");
        }
    }

    #[test]
    fn repeated_names_get_their_own_value_back() {
        let pair = |value: &str| Pair { key: "Cookie".into(), value: value.into() };
        let old = [pair("a"), pair("b")];
        let mut seen = old.clone();
        hide(&mut seen);
        assert_ne!(seen[0].value, seen[1].value);
        let mut kept = [seen[1].clone(), pair("new")]; // the first was removed and another added
        restore(&mut kept, &old, "").unwrap();
        assert_eq!((kept[0].value.as_str(), kept[1].value.as_str()), ("b", "new"));
        assert!(restore(&mut [pair("Bearer ••••")], &[pair("a")], "").is_err());
    }
}
