/// Escaping for HTML attribute values or element text. Delegated entirely to `html-escape`; no custom entity table is maintained.
pub fn escape(value: &str) -> String {
    html_escape::encode_quoted_attribute(value).into_owned()
}

/// Substitute `{{name}}` placeholders in a single pass.
///
/// A single pass is deliberate: filling the title and then the body would let `{{title}}`
/// written in the body be replaced as a placeholder. Unknown names and incomplete `{{`
/// sequences are left as-is — letting authors see their mistake is better than silently swallowing it.
pub(super) fn fill(template: &str, values: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            out.push_str(&rest[start..]);
            return out;
        };
        let name = after[..end].trim();
        if let Some((_, value)) = values.iter().find(|(key, _)| *key == name) {
            out.push_str(value);
        } else {
            out.push_str(&rest[start..start + 2 + end + 2]);
        }
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    out
}
