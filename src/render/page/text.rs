/// 进 HTML 属性或元素文字的转义。统一交给 `html-escape`，不再自己维护实体表。
pub fn escape(value: &str) -> String {
    html_escape::encode_quoted_attribute(value).into_owned()
}

/// 一趟扫过去替换 `{{name}}` 占位符。
///
/// 一趟是刻意的：先填标题再填正文的话，正文里写着 `{{title}}` 会被当成占位符改掉。
/// 认不出的名字与没写全的 `{{` 都原样留着 —— 让作者看见自己写错了，比悄悄吞掉好。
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
