//! Search the web preview of one public Telegram channel, without a Telegram session.
use super::{Hit, Page, Source};
use crate::{
    integration::clean,
    net::{self, Result},
};
use reqwest::Url;
use std::collections::HashSet;
use telluride::html;

pub(super) const MAX_CURSOR: usize = u32::MAX as usize;

fn scope(query: &str) -> Result<(&str, &str)> {
    let (channel, keyword) = query
        .trim()
        .strip_prefix('@')
        .and_then(|s| s.split_once(char::is_whitespace))
        .ok_or("TELEGRAM_SCOPE")?;
    let keyword = keyword.trim();
    if !(4..=32).contains(&channel.len())
        || !channel.as_bytes()[0].is_ascii_alphabetic()
        || !channel
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        || channel.eq_ignore_ascii_case("joinchat")
        || keyword.is_empty()
    {
        return Err("TELEGRAM_SCOPE");
    }
    Ok((channel, keyword))
}

fn first_span<'a>(widget: &'a str, class: &str, end: &str) -> Option<&'a str> {
    widget
        .split_once(&format!("class=\"{class}"))?
        .1
        .split_once('>')?
        .1
        .split_once(end)
        .map(|(value, _)| value)
}

fn parse(html_body: &str, channel: &str, before: usize) -> Result<Page> {
    let history = html_body
        .split_once("class=\"tgme_channel_history ")
        .ok_or("TELEGRAM_PREVIEW")?
        .1;
    let mut entries = history.split(" data-post=\"");
    let _ = entries.next();
    let mut oldest = None;
    let mut seen = HashSet::new();
    let mut items = Vec::new();
    for entry in entries {
        let Some((post, widget)) = entry.split_once('"') else {
            continue;
        };
        let Some((owner, message)) = post.split_once('/') else {
            continue;
        };
        if !owner.eq_ignore_ascii_case(channel) {
            continue;
        }
        let Ok(id) = message.parse::<u32>() else {
            continue;
        };
        let id = id as usize;
        if id == 0 || (before != 0 && id >= before) {
            continue;
        }
        oldest = Some(oldest.map_or(id, |n: usize| n.min(id)));
        if !widget
            .split("<video ")
            .skip(1)
            .filter_map(|s| s.split_once('>'))
            .any(|(tag, _)| {
                html::attr(tag, "class")
                    .is_some_and(|v| v.split_ascii_whitespace().any(|c| c == "js-message_video"))
            })
        {
            continue;
        }
        if !seen.insert(id) {
            continue;
        }
        let url = Url::parse(&format!("https://t.me/{owner}/{id}")).map_err(|_| "URL")?;
        let title = first_span(widget, "tgme_widget_message_text", "</div>")
            .map(|value| {
                let text = super::public::strip_html_tags(&value.replace("<br>", " "));
                let text = telluride::util::html_unescape(&text);
                clean(&text.split_whitespace().collect::<Vec<_>>().join(" "), 180)
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("@{owner} · #{id}"));
        let mut hit = Hit::new(Source::Post("Telegram"), title, url);
        hit.author = format!("@{owner}");
        hit.views =
            first_span(widget, "tgme_widget_message_views", "</span>").and_then(super::parse_count);
        hit.date = widget
            .split_once("<time ")
            .and_then(|(_, tag)| tag.split_once('>'))
            .and_then(|(tag, _)| html::attr(tag, "datetime"))
            .unwrap_or_default();
        items.push(hit);
    }
    items.reverse();
    // The upstream cursor is a post ID, not an array index. Avoid loops and do not
    // claim older pages unless Telegram marks a continuation in its public HTML.
    let next = oldest.filter(|&id| {
        id > 1 && !items.is_empty() && history.contains(&format!("data-before=\"{id}\""))
    });
    Ok(Page { items, next })
}

pub(super) async fn search(query: &str, before: usize) -> Result<Page> {
    let (channel, keyword) = scope(query)?;
    let mut url = Url::parse(&format!("https://t.me/s/{channel}")).map_err(|_| "URL")?;
    url.query_pairs_mut().append_pair("q", keyword);
    if before != 0 {
        url.query_pairs_mut()
            .append_pair("before", &before.to_string());
    }
    let response = net::client(&url, 10, false)
        .await?
        .get(url)
        .send()
        .await
        .map_err(net::request_error)?;
    if response.status().is_redirection() || response.status().as_u16() == 404 {
        return Err("TELEGRAM_PREVIEW");
    }
    let bytes = net::body(response, 1024 * 1024).await?;
    let body = std::str::from_utf8(&bytes).map_err(|_| "PUBLIC_SEARCH")?;
    parse(body, channel, before)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_keeps_only_public_channel_and_keyword() {
        assert_eq!(
            scope(" @Telegram  video hướng dẫn "),
            Ok(("Telegram", "video hướng dẫn"))
        );
        for value in [
            "video",
            "@telegram",
            "@t.me video",
            "@../a video",
            "@joinchat test",
            "@telegram  ",
        ] {
            assert_eq!(scope(value), Err("TELEGRAM_SCOPE"));
        }
    }

    #[test]
    fn extracts_only_videos_in_the_requested_channel_and_paginates() {
        let fixture = r#"<section class="tgme_channel_history js-message_history">
        <a data-before="15"></a>
        <div data-post="telegram/15">text only</div>
        <div data-post="other/16"><video class="js-message_video"></video></div>
        <div data-post="telegram/17"><video src="https://example.org/x" class="tgme_widget_message_video js-message_video"></video>
        <div class="tgme_widget_message_text js-message_text"> A &amp; <mark>B</mark><br>C&#33;</div>
        <span class="tgme_widget_message_views">1.2K</span><time datetime="2026-12-18T00:00:00+00:00"></time></div>
        <div data-post="telegram/17"><video class="js-message_video"></video></div>
        </section>"#;
        let page = parse(fixture, "Telegram", 0).unwrap();
        assert_eq!(page.next, Some(15));
        assert_eq!(page.items.len(), 1);
        let hit = &page.items[0];
        assert_eq!(hit.url.as_str(), "https://t.me/telegram/17");
        assert_eq!(hit.title, "A & B C!");
        assert_eq!(hit.views, Some(1200));
        assert_eq!(hit.date, "2026-12-18T00:00:00+00:00");
        assert!(parse(fixture, "telegram", 17).unwrap().items.is_empty());
        assert!(matches!(
            parse("<html>Open in Telegram</html>", "telegram", 0),
            Err("TELEGRAM_PREVIEW")
        ));
        assert!(
            parse(
                r#"<section class="tgme_channel_history js-message_history"></section>"#,
                "telegram",
                0
            )
            .unwrap()
            .items
            .is_empty()
        );
    }
}
