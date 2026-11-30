use linkify::{LinkFinder, LinkKind};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

/// Turn ordinary web addresses (including stored search citations) into CommonMark autolinks.
pub(crate) fn with_web_links(source: &str) -> String {
    if !source.contains("://") {
        return source.into();
    }
    let mut finder = LinkFinder::new();
    finder.kinds(&[LinkKind::Url]);
    let mut output = String::with_capacity(source.len());
    let mut copied = 0;
    let mut literal = 0;
    for (event, range) in Parser::new_ext(source, Options::ENABLE_TABLES).into_offset_iter() {
        match event {
            Event::Start(Tag::Link { .. } | Tag::Image { .. } | Tag::CodeBlock(_)) => literal += 1,
            Event::End(TagEnd::Link | TagEnd::Image | TagEnd::CodeBlock) => literal -= 1,
            Event::Text(_) if literal == 0 => {
                for link in finder.links(&source[range.clone()]) {
                    if link.as_str().starts_with("https://") || link.as_str().starts_with("http://")
                    {
                        let start = range.start + link.start();
                        output.push_str(&source[copied..start]);
                        output.push('<');
                        output.push_str(link.as_str());
                        output.push('>');
                        copied = range.start + link.end();
                    }
                }
            }
            _ => {}
        }
    }
    output.push_str(&source[copied..]);
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_plain_citations_and_preserves_authored_markdown() {
        let authored =
            "[Docs](https://example.org) `https://example.org`\n\n~~~txt\nhttps://example.org\n~~~";
        let source = format!("{authored}\n\n- 新闻 https://example.org/news?id=34");
        assert_eq!(
            with_web_links(&source),
            format!("{authored}\n\n- 新闻 <https://example.org/news?id=34>")
        );
    }
}

use pulldown_cmark::html;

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
mod rendering_tests {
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
