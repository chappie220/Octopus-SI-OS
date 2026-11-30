use pulldown_cmark::{Event, Options, Parser, html};

pub fn render(source: &str) -> String {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let events = Parser::new_ext(source, options).map(|event| match event {
        Event::Html(value) | Event::InlineHtml(value) => Event::Text(value),
        other => other,
    });
    let mut output = String::new();
    html::push_html(&mut output, events);
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_model_output_as_formatted_text() {
        let html = render(
            "**验证结果**\n\n- 支持\n\n| 能力 | 状态 |\n|---|---|\n| 搜索 | 可用 |\n\n`code`\n\n<script>alert(1)</script>",
        );
        for element in [
            "<strong>验证结果</strong>",
            "<li>支持</li>",
            "<th>能力</th>",
            "<td>可用</td>",
            "<code>code</code>",
            "&lt;script&gt;",
        ] {
            assert!(html.contains(element), "{html}");
        }
    }
}
