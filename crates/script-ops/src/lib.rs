//! Script operations and evaluation-local storage. Core resolves world scopes.
pub mod evaluation;
pub mod flow;
pub mod numeric;
pub mod scope;
use aoww_script::{Script, ScriptValue};
use std::collections::BTreeMap;

/// Ordered array operations: native optional index inserts/shifts and duplicates are retained.
/// Removal by value removes one (first) element. Both selectors must agree when supplied.
pub enum ArrayEdit {
    Insert { value: String, index: Option<usize> },
    Remove { value: Option<String>, index: Option<usize> },
    Clear,
}

pub fn edit_array(arrays: &mut BTreeMap<String, Vec<String>>, name: &str, edit: ArrayEdit) -> bool {
    match edit {
        ArrayEdit::Insert { value, index } => {
            let len = arrays.get(name).map_or(0, Vec::len);
            let at = index.unwrap_or(len);
            if at > len {
                return false;
            }
            arrays.entry(name.into()).or_default().insert(at, value);
        }
        ArrayEdit::Remove { value, index } => {
            let Some(list) = arrays.get_mut(name) else {
                return index.is_none();
            };
            let at = match (index, value) {
                (Some(i), value) => {
                    let Some(existing) = list.get(i) else {
                        return false;
                    };
                    if value.as_ref().is_some_and(|value| value != existing) {
                        return false;
                    }
                    Some(i)
                }
                (None, Some(value)) => list.iter().position(|v| v == &value),
                (None, None) => list.len().checked_sub(1),
            };
            if let Some(at) = at {
                list.remove(at);
            }
        }
        ArrayEdit::Clear => {
            arrays.remove(name);
        }
    }
    true
}

/// Bind named effect arguments without converting expression blocks to text.
pub fn bind_script(script: &Script, args: &Script) -> Option<Script> {
    fn text<'a>(s: &'a str, args: &Script) -> Option<std::borrow::Cow<'a, str>> {
        if !s.contains('$') {
            return Some(std::borrow::Cow::Borrowed(s));
        }
        let mut parts = s.split('$');
        let mut out = parts.next()?.to_owned();
        while let Some(name) = parts.next() {
            if name.is_empty() {
                return None;
            }
            out.push_str(args.get(name)?.as_str()?);
            out.push_str(parts.next()?);
        }
        Some(std::borrow::Cow::Owned(out))
    }
    fn value(v: &ScriptValue, args: &Script) -> Option<ScriptValue> {
        match v {
            ScriptValue::Scalar(s) | ScriptValue::OriginalScalar(s) => {
                if let Some(name) = s.strip_prefix('$').and_then(|s| s.strip_suffix('$'))
                    && !name.is_empty()
                    && !name.contains('$')
                {
                    return args.get(name).cloned();
                }
                match text(s, args)? {
                    std::borrow::Cow::Borrowed(_) => Some(v.clone()),
                    std::borrow::Cow::Owned(bound) => {
                        if bound == *s {
                            Some(v.clone())
                        } else {
                            Some(ScriptValue::Scalar(bound))
                        }
                    }
                }
            }
            ScriptValue::Block(b) => Some(ScriptValue::Block(bind_script(b, args)?)),
        }
    }
    let mut items = Vec::with_capacity(script.items.len());
    for item in &script.items {
        let key = match &item.key {
            Some(key) => Some(text(key, args)?.into_owned()),
            None => None,
        };
        items.push(aoww_script::ScriptItem { key, op: item.op, value: value(&item.value, args)? });
    }
    Some(Script { items })
}

#[cfg(test)]
#[path = "lib_unit_tests.rs"]
mod tests;
