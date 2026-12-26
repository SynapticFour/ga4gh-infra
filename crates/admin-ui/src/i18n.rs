//! German and French for the admin UI.
//!
//! Templates and handlers stay in English. A response layer translates the
//! rendered HTML: trimmed text nodes, the `placeholder`, `title`, `aria-label`
//! and `hx-confirm` attributes, and string literals inside inline scripts.
//! The catalog lives in [`crate::i18n_catalog`]; a test checks that every text
//! in the templates has an entry.
//!
//! The language comes from `?lang=` (which also sets the `admin_lang` cookie),
//! then that cookie, then `Accept-Language`. Anything else is English.

use axum::body::{to_bytes, Body};
use axum::extract::Request;
use axum::http::{header, HeaderMap, HeaderValue};
use axum::middleware::Next;
use axum::response::Response;

use crate::i18n_catalog::STRINGS;

/// Cookie that remembers the chosen language.
pub const LANG_COOKIE: &str = "admin_lang";

/// Largest HTML body the layer translates; bigger bodies pass unchanged.
const MAX_HTML: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    De,
    Fr,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::De => "de",
            Lang::Fr => "fr",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        let primary = raw
            .trim()
            .split(['-', '_'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        match primary.as_str() {
            "en" => Some(Lang::En),
            "de" => Some(Lang::De),
            "fr" => Some(Lang::Fr),
            _ => None,
        }
    }

    /// First supported language in `Accept-Language`, by quality then order.
    pub fn from_accept_language(raw: &str) -> Option<Self> {
        let mut best: Option<(f32, usize, Lang)> = None;
        for (index, part) in raw.split(',').enumerate() {
            let mut pieces = part.split(';');
            let tag = pieces.next().unwrap_or_default();
            let quality = pieces
                .find_map(|p| p.trim().strip_prefix("q="))
                .and_then(|q| q.parse::<f32>().ok())
                .unwrap_or(1.0);
            if quality <= 0.0 {
                continue;
            }
            if let Some(lang) = Lang::parse(tag) {
                let better = match best {
                    None => true,
                    Some((q, i, _)) => quality > q || (quality == q && index < i),
                };
                if better {
                    best = Some((quality, index, lang));
                }
            }
        }
        best.map(|(_, _, lang)| lang)
    }
}

fn query_lang(uri: &axum::http::Uri) -> Option<Lang> {
    uri.query()?.split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=')?;
        (key == "lang").then(|| Lang::parse(value)).flatten()
    })
}

fn cookie_lang(headers: &HeaderMap) -> Option<Lang> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .find_map(|part| {
            let (name, value) = part.trim().split_once('=')?;
            (name == LANG_COOKIE).then(|| Lang::parse(value)).flatten()
        })
}

/// Language for a request: `?lang=`, cookie, `Accept-Language`, English.
pub fn pick(uri: &axum::http::Uri, headers: &HeaderMap) -> (Lang, bool) {
    if let Some(lang) = query_lang(uri) {
        return (lang, true);
    }
    let lang = cookie_lang(headers)
        .or_else(|| {
            headers
                .get(header::ACCEPT_LANGUAGE)
                .and_then(|value| value.to_str().ok())
                .and_then(Lang::from_accept_language)
        })
        .unwrap_or(Lang::En);
    (lang, false)
}

/// Response layer: translate HTML for the request's language.
pub async fn layer(request: Request, next: Next) -> Response {
    let (lang, from_query) = pick(request.uri(), request.headers());
    let response = next.run(request).await;
    let (mut parts, body) = response.into_parts();
    if from_query {
        let cookie = format!(
            "{LANG_COOKIE}={}; Path=/; Max-Age=31536000; SameSite=Lax",
            lang.code()
        );
        if let Ok(value) = HeaderValue::from_str(&cookie) {
            parts.headers.append(header::SET_COOKIE, value);
        }
    }
    let is_html = parts
        .headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("text/html"));
    if lang == Lang::En || !is_html {
        return Response::from_parts(parts, body);
    }
    let bytes = match to_bytes(body, MAX_HTML).await {
        Ok(bytes) => bytes,
        Err(_) => return Response::from_parts(parts, Body::empty()),
    };
    let translated = match std::str::from_utf8(&bytes) {
        Ok(text) => translate_html(text, lang),
        Err(_) => return Response::from_parts(parts, Body::from(bytes)),
    };
    parts.headers.remove(header::CONTENT_LENGTH);
    parts.headers.insert(
        header::CONTENT_LANGUAGE,
        HeaderValue::from_static(lang.code()),
    );
    Response::from_parts(parts, Body::from(translated))
}

fn entry(lang: Lang, en: &str) -> Option<&'static str> {
    let (_, de, fr) = STRINGS.iter().find(|(key, _, _)| *key == en)?;
    match lang {
        Lang::De => Some(*de),
        Lang::Fr => Some(*fr),
        Lang::En => None,
    }
}

/// Translate one plain-text string (not HTML-escaped). `None` when no entry fits.
pub fn translate_text(text: &str, lang: Lang) -> Option<String> {
    if lang == Lang::En {
        return None;
    }
    if let Some(found) = entry(lang, text) {
        return Some(found.to_string());
    }
    for (key, de, fr) in STRINGS {
        if !key.contains("{}") {
            continue;
        }
        if let Some(captures) = match_pattern(key, text) {
            let target = match lang {
                Lang::De => *de,
                Lang::Fr => *fr,
                Lang::En => continue,
            };
            let mut out = String::new();
            let mut values = captures.into_iter();
            let mut pieces = target.split("{}").peekable();
            while let Some(piece) = pieces.next() {
                out.push_str(piece);
                if pieces.peek().is_some() {
                    let value = values.next().unwrap_or_default();
                    out.push_str(&entry(lang, &value).map(str::to_string).unwrap_or(value));
                }
            }
            return Some(out);
        }
    }
    None
}

/// Match `text` against a pattern with `{}` holes; returns the hole values.
fn match_pattern(pattern: &str, text: &str) -> Option<Vec<String>> {
    let parts: Vec<&str> = pattern.split("{}").collect();
    let first = parts.first()?;
    let last = parts.last()?;
    let rest = text.strip_prefix(first)?;
    if rest.len() < last.len() {
        return None;
    }
    let mut cursor = rest.strip_suffix(last)?;
    let mut values = Vec::new();
    for literal in &parts[1..parts.len() - 1] {
        let at = cursor.find(literal)?;
        values.push(cursor[..at].to_string());
        cursor = &cursor[at + literal.len()..];
    }
    values.push(cursor.to_string());
    if values.iter().any(|value| value.is_empty()) {
        return None;
    }
    Some(values)
}

fn unescape(text: &str) -> String {
    text.replace("&#x27;", "'")
        .replace("&#39;", "'")
        .replace("&#x2f;", "/")
        .replace("&#x2F;", "/")
        .replace("&#47;", "/")
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#x27;")
}

/// Translate a text node, keeping the surrounding whitespace.
fn translate_node(raw: &str, lang: Lang) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let translated = translate_text(&unescape(trimmed), lang)?;
    let start = raw.len() - raw.trim_start().len();
    let end = raw.trim_end().len();
    Some(format!(
        "{}{}{}",
        &raw[..start],
        escape(&translated),
        &raw[end..]
    ))
}

const ATTRS: &[&str] = &["placeholder", "title", "aria-label", "hx-confirm"];

fn translate_tag(tag: &str, lang: Lang) -> String {
    let mut out = tag.to_string();
    if tag.starts_with("<html") {
        out = out.replacen("lang=\"en\"", &format!("lang=\"{}\"", lang.code()), 1);
    }
    for attr in ATTRS {
        let needle = format!(" {attr}=\"");
        let mut search_from = 0;
        while let Some(found) = out[search_from..].find(&needle) {
            let value_start = search_from + found + needle.len();
            let Some(len) = out[value_start..].find('"') else {
                break;
            };
            let value = &out[value_start..value_start + len];
            let replacement = translate_text(&unescape(value), lang).map(|t| escape(&t));
            match replacement {
                Some(new_value) => {
                    out.replace_range(value_start..value_start + len, &new_value);
                    search_from = value_start + new_value.len();
                }
                None => search_from = value_start + len,
            }
        }
    }
    out
}

/// Replace whole quoted string literals in an inline script that are catalog keys.
fn translate_script(script: &str, lang: Lang) -> String {
    let mut out = String::with_capacity(script.len());
    let bytes = script.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let quote = bytes[i];
        if quote == b'\'' || quote == b'"' {
            if let Some(len) = script[i + 1..].find(quote as char) {
                let literal = &script[i + 1..i + 1 + len];
                if !literal.contains('\n') {
                    if let Some(found) = entry(lang, literal) {
                        let safe = found.replace('\\', "\\\\").replace(quote as char, "\\'");
                        out.push(quote as char);
                        out.push_str(&safe);
                        out.push(quote as char);
                        i += len + 2;
                        continue;
                    }
                }
            }
        }
        let ch = script[i..].chars().next().unwrap_or_default();
        out.push(ch);
        i += ch.len_utf8().max(1);
    }
    out
}

/// Translate rendered admin HTML into `lang`.
pub fn translate_html(html: &str, lang: Lang) -> String {
    if lang == Lang::En {
        return html.to_string();
    }
    let mut out = String::with_capacity(html.len() + html.len() / 8);
    let mut rest = html;
    while !rest.is_empty() {
        match rest.find('<') {
            None => {
                out.push_str(&translate_node(rest, lang).unwrap_or_else(|| rest.to_string()));
                break;
            }
            Some(0) => {
                let end = rest.find('>').map(|i| i + 1).unwrap_or(rest.len());
                let tag = &rest[..end];
                out.push_str(&translate_tag(tag, lang));
                rest = &rest[end..];
                let lower = tag.to_ascii_lowercase();
                // Data and code stay as they are: identifiers, JSON, user input.
                let verbatim = ["<code", "<pre", "<textarea"]
                    .iter()
                    .find(|open| {
                        lower.starts_with(*open) && lower[open.len()..].starts_with([' ', '>'])
                    })
                    .map(|open| format!("</{}", &open[1..]));
                if let Some(close) = verbatim {
                    let body_end = rest.to_ascii_lowercase().find(&close).unwrap_or(rest.len());
                    out.push_str(&rest[..body_end]);
                    rest = &rest[body_end..];
                    continue;
                }
                if lower.starts_with("<script") || lower.starts_with("<style") {
                    let close = if lower.starts_with("<script") {
                        "</script"
                    } else {
                        "</style"
                    };
                    let body_end = rest.to_ascii_lowercase().find(close).unwrap_or(rest.len());
                    let body = &rest[..body_end];
                    if lower.starts_with("<script") {
                        out.push_str(&translate_script(body, lang));
                    } else {
                        out.push_str(body);
                    }
                    rest = &rest[body_end..];
                }
            }
            Some(at) => {
                let text = &rest[..at];
                out.push_str(&translate_node(text, lang).unwrap_or_else(|| text.to_string()));
                rest = &rest[at..];
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_query_then_cookie_then_accept_language() {
        let mut headers = HeaderMap::new();
        headers.insert(header::ACCEPT_LANGUAGE, "fr-CH, de;q=0.9".parse().unwrap());
        let uri: axum::http::Uri = "/dac".parse().unwrap();
        assert_eq!(pick(&uri, &headers), (Lang::Fr, false));
        headers.insert(header::COOKIE, "x=1; admin_lang=de".parse().unwrap());
        assert_eq!(pick(&uri, &headers), (Lang::De, false));
        let uri: axum::http::Uri = "/dac?lang=en".parse().unwrap();
        assert_eq!(pick(&uri, &headers), (Lang::En, true));
        assert_eq!(
            Lang::from_accept_language("es, de;q=0.5, fr;q=0.8"),
            Some(Lang::Fr)
        );
        assert_eq!(Lang::from_accept_language("es, it"), None);
    }

    #[test]
    fn translates_text_attributes_and_scripts() {
        let html = r#"<html lang="en"><title>Dashboard · GA4GH Admin</title>
<a href="/dac">DAC Queue</a> <input placeholder="researcher or dataset id">
<td> Approved </td><span>✓ Approved — no further action</span>
<script>el.textContent = 'Action failed'; var x = 'Unlisted';</script>
<p>Compatible — score 100&#x2f;100</p><p>Unlisted text</p>
<code>Active</code><pre>Approved</pre></html>"#;
        let de = translate_html(html, Lang::De);
        assert!(de.contains(r#"<html lang="de">"#));
        assert!(de.contains("<title>Übersicht · GA4GH-Verwaltung</title>"));
        assert!(de.contains(">Freigaben</a>"));
        assert!(de.contains(r#"placeholder="ID von Person oder Datensatz""#));
        assert!(de.contains("<td> Freigegeben </td>"));
        assert!(de.contains("✓ Freigegeben – nichts weiter zu tun"));
        assert!(de.contains("'Aktion fehlgeschlagen'"));
        assert!(de.contains("'Unlisted'"));
        assert!(de.contains("Passt – 100/100 Punkte"));
        assert!(de.contains("<p>Unlisted text</p>"));
        assert!(de.contains("<code>Active</code><pre>Approved</pre>"));
        assert_eq!(translate_html(html, Lang::En), html);
    }

    #[test]
    fn event_labels_translate_their_parts() {
        assert_eq!(
            translate_text("Access request approved by system", Lang::Fr).as_deref(),
            Some("Demande acceptée par système")
        );
        assert_eq!(
            translate_text("Grant issued to alice for Demo Cohort", Lang::De).as_deref(),
            Some("Berechtigung für alice an Demo Cohort erteilt")
        );
        assert_eq!(
            translate_text("12 min ago", Lang::De).as_deref(),
            Some("vor 12 min")
        );
    }

    #[test]
    fn catalog_has_no_duplicates_and_complete_rows() {
        let mut seen = std::collections::HashSet::new();
        for (en, de, fr) in STRINGS {
            assert!(seen.insert(*en), "duplicate key {en:?}");
            assert!(
                !de.is_empty() && !fr.is_empty(),
                "missing translation for {en:?}"
            );
            assert_eq!(en.matches("{}").count(), de.matches("{}").count(), "{en:?}");
            assert_eq!(en.matches("{}").count(), fr.matches("{}").count(), "{en:?}");
        }
    }

    /// Every English text in the templates has a catalog entry.
    #[test]
    fn every_template_text_is_in_the_catalog() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("templates");
        let mut missing = Vec::new();
        let mut checked = 0;
        let mut stack = vec![dir];
        while let Some(path) = stack.pop() {
            for item in std::fs::read_dir(&path).expect("templates dir") {
                let item = item.expect("entry").path();
                if item.is_dir() {
                    stack.push(item);
                    continue;
                }
                let source = std::fs::read_to_string(&item).expect("template");
                for text in template_texts(&source) {
                    checked += 1;
                    if translate_text(&text, Lang::De).is_none() {
                        missing.push(format!("{}: {text}", item.display()));
                    }
                }
            }
        }
        assert!(checked > 150, "only {checked} template texts found");
        assert!(
            missing.is_empty(),
            "untranslated template text:\n{}",
            missing.join("\n")
        );
    }

    /// Text nodes of a template, with Askama expressions as `{}` and control tags removed.
    fn template_texts(source: &str) -> Vec<String> {
        let mut texts = Vec::new();
        let mut body = String::new();
        let mut rest = source;
        while let Some(start) = rest.find("<script") {
            body.push_str(&rest[..start]);
            rest = rest[start..]
                .split_once("</script>")
                .map(|(_, r)| r)
                .unwrap_or("");
        }
        body.push_str(rest);
        let mut plain = String::new();
        let mut in_tag = false;
        let mut chars = body.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '{' if chars.peek() == Some(&'%') => {
                    for d in chars.by_ref() {
                        if d == '}' {
                            break;
                        }
                    }
                    plain.push('\n');
                }
                '{' if chars.peek() == Some(&'{') && !in_tag => {
                    while let Some(d) = chars.next() {
                        if d == '}' && chars.peek() == Some(&'}') {
                            chars.next();
                            break;
                        }
                    }
                    plain.push('\u{1}');
                }
                '<' => {
                    in_tag = true;
                    plain.push('\n');
                }
                '>' if in_tag => in_tag = false,
                _ if in_tag => {}
                _ => plain.push(c),
            }
        }
        for line in plain.split('\n') {
            let text = line.trim();
            if text.is_empty() || !text.chars().any(|c| c.is_ascii_alphabetic()) {
                continue;
            }
            // Pure expressions, code samples and identifiers stay as they are.
            let without = text.replace('\u{1}', "");
            if without.trim().chars().all(|c| !c.is_ascii_alphabetic()) {
                continue;
            }
            if without.contains('/') && !without.contains(' ') || without.starts_with("demo.") {
                continue;
            }
            texts.push(text.replace('\u{1}', "X"));
        }
        texts
    }

    #[test]
    fn missing_duo_codes_are_translated_around_the_codes() {
        assert_eq!(
            translate_text("For the committee — missing: NPU, IRB", Lang::De).as_deref(),
            Some("Vom Komitee zu prüfen – es fehlt: NPU, IRB")
        );
        assert_eq!(
            translate_text("Purpose not permitted — missing: HMB", Lang::Fr).as_deref(),
            Some("Finalité non autorisée — manque : HMB")
        );
    }
}
