//! Quoted arguments preserve Windows paths literally; backslashes are not escapes.
pub(super) fn words(line: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut token = String::new();
    let mut quote = None;
    let mut started = false;
    for ch in line.chars() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else {
                token.push(ch);
            }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
            started = true;
        } else if ch == '#' && !started {
            break;
        } else if ch.is_whitespace() {
            if started {
                out.push(std::mem::take(&mut token));
                started = false;
            }
        } else {
            token.push(ch);
            started = true;
        }
    }
    if quote.is_some() {
        return Err("unterminated quoted argument".into());
    }
    if started {
        out.push(token);
    }
    Ok(out)
}

#[cfg(test)]
#[path = "args_unit_tests.rs"]
mod tests;
