//! `shared/redact.ts`: nothing secret in a log line or in Diagnostics.

use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

static TEXT: LazyLock<[(Regex, &str); 4]> = LazyLock::new(|| {
    let r = |s: &str| Regex::new(s).expect("a fixed pattern");
    [
        (r(r"eyJ[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]*"), "[REDACTED_JWT]"),
        (r(r"(?i)(Bearer|Basic)\s+[A-Za-z0-9._~+/=-]+"), "$1 [REDACTED]"),
        (r(r#"(?i)(-[a-z-]*(?:token|auth|password)[a-z-]*=)[^\s"]+"#), "$1[REDACTED]"),
        (r(r"HDEV-[A-Za-z0-9-]{6,}"), "[REDACTED_KEY]"),
    ]
});
static KEY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(token|authorization|password|passwd|secret|jwt|cookie|entitlement|credential|henrik|api_?key|key$)").expect("a fixed pattern"));

pub fn text(s: &str) -> String {
    TEXT.iter().fold(s.to_owned(), |s, (r, with)| r.replace_all(&s, *with).into_owned())
}

/// A copy without secret-looking keys and token-like texts.
pub fn json(v: &Value) -> Value {
    match v {
        Value::String(s) => Value::String(text(s)),
        Value::Array(l) => l.iter().map(json).collect(),
        Value::Object(o) => {
            let one = |(k, v): (&String, &Value)| (k.clone(), if KEY.is_match(k) && (v.is_string() || v.is_number()) { "[REDACTED]".into() } else { json(v) });
            Value::Object(o.iter().map(one).collect())
        }
        v => v.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json as j;

    #[test]
    fn tokens_keys_and_passwords_never_show() {
        let jwt = "eyJhbGciOiJSUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.sig-nature_1";
        assert_eq!(text(&format!("got {jwt} for it")), "got [REDACTED_JWT] for it");
        assert_eq!(text("Authorization: Bearer abc.def-ghi"), "Authorization: Bearer [REDACTED]");
        assert_eq!(text("run -remoting-auth-token=s3cret --x \"y\""), "run -remoting-auth-token=[REDACTED] --x \"y\"");
        assert_eq!(text("key HDEV-1234abcd-9 used"), "key [REDACTED_KEY] used");
        assert_eq!(text("nothing here"), "nothing here");
        let v = j!({ "accessToken": "a", "TeamMatchToken": "b", "count": 3, "Key": 5, "list": [{ "password": "p", "name": "n" }], "tokens": { "x": 1 }, "said": format!("x {jwt}") });
        assert_eq!(
            json(&v),
            j!({ "accessToken": "[REDACTED]", "TeamMatchToken": "[REDACTED]", "count": 3, "Key": "[REDACTED]", "list": [{ "password": "[REDACTED]", "name": "n" }], "tokens": { "x": 1 }, "said": "x [REDACTED_JWT]" })
        );
    }
}
