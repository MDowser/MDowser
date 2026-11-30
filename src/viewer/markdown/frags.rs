// Copyright (c) 2026 MDowser
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `viewer::markdown::frags`: inline fragment collection.
//!
//! Walks the owned event stream into [`Frag`]s: styles, (absolutized)
//! links, images, coalesced text, block-text caps and the light/dark
//! theme-twin logo collapse. Code spans and images keep their own
//! event forms; everything else lands here.

use super::*;

/// Bounded image alt text, assembled in ONE pass over the fragments.
///
/// Re-counting `alt.chars()` after every append made a long alt split into
/// many inline events quadratic (and that ran per image per frame). Now the
/// running char count is maintained while appending; the result is identical
/// because `truncate_chars` respects the exact remaining budget.
pub(super) fn alt_text(frags: &[Frag<'_>]) -> String {
    let mut alt = String::new();
    let mut used = 0usize;
    for f in frags {
        let room = MAX_IMAGE_ALT_CHARS.saturating_sub(used);
        if room == 0 {
            break;
        }
        let text = if f.text.as_ref() == "\n" {
            " "
        } else {
            f.text.as_ref()
        };
        let piece = truncate_chars(text, room);
        used = used.saturating_add(piece.chars().count());
        alt.push_str(&piece);
    }
    alt.trim().to_string()
}

/// Collects inline content until the next `End` event (left unconsumed).
///
/// - Recurses for emphasis / strong / strikethrough / links / images.
/// - Returns the fragments in order, with style flags and (non-empty)
///   absolute link destinations.
/// - `in_cell`: table cells render task markers as `[x]` text (no widget).
#[allow(clippy::too_many_arguments)]
pub(super) fn collect_inline<'e>(
    events: &'e [Event<'static>],
    i: &mut usize,
    ctx: &mut RenderCtx,
    strong: bool,
    em: bool,
    strike: bool,
    code: bool,
    link: Option<&Arc<str>>,
    in_cell: bool,
) -> Vec<Frag<'e>> {
    let mut out: Vec<Frag<'e>> = Vec::new();
    while *i < events.len() {
        match &events[*i] {
            Event::End(_) => break,
            Event::Start(Tag::Emphasis) => {
                *i += 1;
                let inner = collect_inline_nested(
                    events, i, ctx, strong, true, strike, code, link, in_cell,
                );
                if *i < events.len() {
                    *i += 1;
                }
                out.extend(inner);
            }
            Event::Start(Tag::Strong) => {
                *i += 1;
                let inner =
                    collect_inline_nested(events, i, ctx, true, em, strike, code, link, in_cell);
                if *i < events.len() {
                    *i += 1;
                }
                out.extend(inner);
            }
            Event::Start(Tag::Strikethrough) => {
                *i += 1;
                let inner =
                    collect_inline_nested(events, i, ctx, strong, em, true, code, link, in_cell);
                if *i < events.len() {
                    *i += 1;
                }
                out.extend(inner);
            }
            Event::Start(Tag::Link { dest_url, .. }) => {
                // Pre-resolved at load time (`DestCache`): an unknown anchor
                // or a non-navigable scheme arrives as the inert `""`. A
                // destination past the navigation cap was made inert there
                // too, so nothing is parsed per frame. The handle is shared:
                // every fragment of this link clones the `Arc`, never the
                // URL string.
                let abs = ctx.dests.link_rc(dest_url).unwrap_or_else(empty_link);
                *i += 1;
                let inner = collect_inline_nested(
                    events,
                    i,
                    ctx,
                    strong,
                    em,
                    strike,
                    code,
                    Some(&abs),
                    in_cell,
                );
                if *i < events.len() {
                    *i += 1;
                }
                out.extend(inner);
            }
            Event::Start(Tag::Image {
                dest_url, title, ..
            }) => {
                // Pre-resolved at load time: an over-long source and every
                // `#frag` (an image never navigates) arrive as `None`.
                let abs = ctx.dests.image_rc(dest_url);
                // Bound the tooltip before building its shared handle: the
                // title arrives unbounded from the parser, and a multi-MB one
                // used to be cloned per frame before the display-side
                // truncation. A short title stays borrowed, so the only
                // allocation is the interned `Arc<str>` in `real_image_frag`.
                let title = truncate_chars(title, MAX_IMAGE_TITLE_CHARS);
                *i += 1;
                let alt_frags =
                    collect_inline_nested(events, i, ctx, strong, em, strike, false, None, in_cell);
                if *i < events.len() {
                    *i += 1;
                }
                // Bound the alt while collecting (same reason): stop once the
                // display cap is reached instead of concatenating megabytes.
                // `alt_text` uses a running char count, so a long alt split
                // into many events never rescans its own prefix per frame.
                let alt = alt_text(&alt_frags);
                let Some(abs) = abs else {
                    // Unfetchable destination (non-https / inert): keep the
                    // textual placeholder; inside a link it stays clickable.
                    let placeholder = if alt.is_empty() {
                        std::borrow::Cow::Borrowed("[image]")
                    } else {
                        std::borrow::Cow::Owned(format!("[image: {alt}]"))
                    };
                    out.push(make_frag(placeholder, strong, em, strike, false, link));
                    continue;
                };
                // Theme twins (`logo-light.svg` immediately followed by
                // `logo-dark.svg`) are ONE logo in two variants: the
                // site's CSS shows only the one matching the theme, so
                // collapse the pair. The dark twin is also never
                // registered for fetching.
                let prev_url = out
                    .last()
                    .and_then(|f| f.image.as_ref())
                    .map(|img| img.url.clone());
                let keep_prev = prev_url
                    .as_deref()
                    .and_then(|prev| theme_twin_choice(prev, &abs, ctx.dark));
                match keep_prev {
                    Some(true) => {} // keep the twin already collected
                    Some(false) => {
                        out.pop(); // the new variant wins: drop the twin
                        out.push(real_image_frag(alt, strong, em, strike, link, abs, title));
                    }
                    None => {
                        out.push(real_image_frag(alt, strong, em, strike, link, abs, title));
                    }
                }
            }
            Event::Text(t) => {
                out.push(make_frag(t.as_ref(), strong, em, strike, code, link));
                *i += 1;
            }
            Event::Code(c) => {
                out.push(make_frag(c.as_ref(), strong, em, strike, true, link));
                *i += 1;
            }
            Event::Html(h) | Event::InlineHtml(h) => {
                if is_html_comment(h) {
                    // An HTML comment is invisible (browser semantics): it
                    // leaves NO fragment, not even a space, so
                    // `foo<!-- x -->bar` reads `foobar`.
                    *i += 1;
                    continue;
                }
                if let Some(ty) = crate::markdown::document::badge_open(h) {
                    *i += 1;
                    out.push(collect_badge(events, i, badge_kind(&ty)));
                    continue;
                }
                if crate::markdown::document::is_badge_close(h) {
                    // A stray close tag: nothing to draw.
                    *i += 1;
                    continue;
                }
                if is_html_break(h) {
                    out.push(newline_frag());
                } else {
                    out.push(space_frag());
                }
                *i += 1;
            }
            Event::SoftBreak => {
                out.push(space_frag());
                *i += 1;
            }
            Event::HardBreak => {
                out.push(newline_frag());
                *i += 1;
            }
            Event::FootnoteReference(label) => {
                // Raised small marker showing the reference NUMBER (a
                // superscript), clickable when the definition exists.
                // `footnote_id` returns the RESERVED anchor (`fn-<label>` or
                // its deduped form), so a colliding heading id never hijacks
                // the jump; `footnote_number` is the 1-based ordinal in
                // first-reference order.
                let label =
                    crate::util::truncate_chars(label, crate::config::MAX_FOOTNOTE_LABEL_CHARS);
                let link = ctx
                    .anchors
                    .footnote_id(&label)
                    .map(|anchor| Arc::<str>::from(format!("#{anchor}")));
                let text = ctx
                    .anchors
                    .footnote_number(&label)
                    .map_or_else(|| label.to_string(), |n| n.to_string());
                out.push(sup_frag(text, link.as_ref()));
                *i += 1;
            }
            Event::TaskListMarker(checked) => {
                if in_cell {
                    // Inside tables there is no room for a widget: text fallback.
                    out.push(make_frag(
                        if *checked { "[x] " } else { "[ ] " },
                        strong,
                        em,
                        strike,
                        false,
                        link,
                    ));
                } else if let Some(it) = ctx.item.as_mut() {
                    if it.check.is_none() {
                        it.check = Some(*checked);
                    }
                }
                *i += 1;
            }
            // Blocks inside inline context: stop (callers handle blocks).
            Event::Start(_) => break,
            _ => *i += 1,
        }
    }
    coalesce_text(out)
}

/// Maps an `<Badge type="…">` value to its pill accent.
fn badge_kind(ty: &str) -> crate::viewer::inline::Badge {
    use crate::viewer::inline::Badge;
    // `eq_ignore_ascii_case` rather than a per-badge `to_ascii_lowercase`
    // allocation: the fragment walk runs on every frame.
    if ["note", "info", "default", "blue"]
        .iter()
        .any(|k| ty.eq_ignore_ascii_case(k))
    {
        Badge::Note
    } else if ["tip", "success", "green"]
        .iter()
        .any(|k| ty.eq_ignore_ascii_case(k))
    {
        Badge::Tip
    } else if ["warning", "warn", "yellow"]
        .iter()
        .any(|k| ty.eq_ignore_ascii_case(k))
    {
        Badge::Warning
    } else if ["caution", "danger", "error", "red"]
        .iter()
        .any(|k| ty.eq_ignore_ascii_case(k))
    {
        Badge::Caution
    } else {
        Badge::Neutral
    }
}

/// Consumes a badge's content (until its close marker) into ONE pill
/// fragment. An unclosed badge stops at the block end, so it never eats the
/// rest of the document.
fn collect_badge<'e>(
    events: &[Event<'static>],
    i: &mut usize,
    badge: crate::viewer::inline::Badge,
) -> Frag<'e> {
    let mut buf = String::new();
    let mut depth = 1usize;
    while *i < events.len() {
        match &events[*i] {
            Event::End(_) => break,
            Event::Html(h) | Event::InlineHtml(h) => {
                if crate::markdown::document::badge_open(h).is_some() {
                    depth += 1;
                } else if crate::markdown::document::is_badge_close(h) {
                    depth -= 1;
                    if depth == 0 {
                        *i += 1;
                        break;
                    }
                }
            }
            Event::Text(t) | Event::Code(t) => buf.push_str(t),
            Event::SoftBreak | Event::HardBreak => buf.push(' '),
            _ => {}
        }
        *i += 1;
    }
    badge_frag(buf, badge)
}

/// Merges adjacent text fragments that share the same style and link.
///
/// `pulldown-cmark` splits runs like `[!NOTE]` into several `Text` events
/// (`[`, `!NOTE`, `]`); callout detection, marker stripping and the
/// skip-link label all need the whole run. Hard-break fragments (`"\n"`)
/// are never merged, so `visual_lines` still splits correctly.
pub(super) fn coalesce_text(mut frags: Vec<Frag<'_>>) -> Vec<Frag<'_>> {
    // In-place compaction: `dedup_by` passes `(later, earlier)` (opposite
    // slice order), so appending into `earlier` and returning `true` merges
    // without building a second `Vec` per inline run.
    frags.dedup_by(|later, earlier| {
        if !mergeable_text(later) || !mergeable_text(earlier) {
            return false;
        }
        if earlier.strong != later.strong
            || earlier.em != later.em
            || earlier.strike != later.strike
            || earlier.code != later.code
            || earlier.link != later.link
        {
            return false;
        }
        // Append in place: `to_mut` keeps borrowing when possible; a run of
        // borrowed `Text` events becomes one owned string only on the first
        // real merge.
        earlier.text.to_mut().push_str(later.text.as_ref());
        true
    });
    frags
}

/// `true` when a fragment can join (or receive) a coalesced text run:
/// plain text with shared style/link only. Images, superscript footnote
/// markers, badges and hard breaks stay their own fragments.
fn mergeable_text(f: &Frag<'_>) -> bool {
    f.image.is_none() && !f.sup && f.badge.is_none() && !f.text.contains('\n')
}

/// Counts the chars of `text`, stopping once more than `limit` are seen.
/// `limit + 1` means "over the limit" without scanning a multi-MB fragment:
/// the char-aware truncation pass runs per frame and a plain `chars().count()`
/// on one giant unfenced paragraph would be O(body) every repaint.
fn count_chars_up_to(text: &str, limit: usize) -> usize {
    text.chars().take(limit.saturating_add(1)).count()
}

/// Caps one block's rendered text
/// ([`crate::config::MAX_RENDERED_BLOCK_CHARS`]).
///
/// Returns the fragments unchanged when they fit; otherwise truncates the
/// overflowing fragment and appends a bounded notice. Image fragments keep
/// their alt text (already capped at capture time) and do not consume the
/// budget. Runs on every frame like the rest of the viewer, so the fit check
/// must be allocation-free.
pub(super) fn cap_block_text<'a>(frags: Vec<Frag<'a>>) -> Vec<Frag<'a>> {
    let cap = crate::config::MAX_RENDERED_BLOCK_CHARS;
    // Fast path (the common case): char count never exceeds byte count, so
    // a block under `cap` BYTES cannot need truncation. Only pathological
    // blocks pay for the char-aware pass: a repaint must not rescan every
    // paragraph of the document.
    let mut bytes = 0usize;
    let mut over = false;
    for f in &frags {
        if f.image.is_none() {
            bytes = bytes.saturating_add(f.text.len());
            if bytes > cap {
                over = true;
                break;
            }
        }
    }
    if !over {
        return frags;
    }
    let mut out: Vec<Frag<'a>> = Vec::with_capacity(frags.len() + 1);
    let mut used = 0usize;
    let mut truncated = false;
    for mut f in frags {
        // Image fragments never consume the budget and are never dropped:
        // they stay in place even after the text cut-off (a paragraph past
        // the cap used to lose every image that followed the truncation).
        if f.image.is_some() {
            out.push(f);
            continue;
        }
        if truncated {
            continue;
        }
        let remaining = cap.saturating_sub(used);
        if remaining == 0 {
            // The budget is already full: do not keep a one-character crumb
            // via `truncate_chars(.., remaining.max(1))` (that made the kept
            // text `cap + 1` chars). Drop the fragment and let the bounded
            // notice below mark the cut-off.
            truncated = true;
            continue;
        }
        let chars = count_chars_up_to(f.text.as_ref(), remaining);
        if chars <= remaining {
            used += chars;
            out.push(f);
            continue;
        }
        f.text = std::borrow::Cow::Owned(truncate_chars(f.text.as_ref(), remaining).into_owned());
        out.push(f);
        truncated = true;
    }
    if truncated {
        out.push(make_frag(
            " … [truncated]",
            false,
            false,
            false,
            false,
            None,
        ));
    }
    out
}

/// Recurses into one nested inline context unless [`MAX_RENDER_DEPTH`] is
/// reached: then the inner content is flattened (text/code/breaks, no nested
/// styling) without recursing, so hostile `***…`/`[…]` nesting cannot
/// overflow the stack. `*i` is left ON the matching `End`, like
/// [`collect_inline`].
#[allow(clippy::too_many_arguments)]
pub(super) fn collect_inline_nested<'e>(
    events: &'e [Event<'static>],
    i: &mut usize,
    ctx: &mut RenderCtx,
    strong: bool,
    em: bool,
    strike: bool,
    code: bool,
    link: Option<&Arc<str>>,
    in_cell: bool,
) -> Vec<Frag<'e>> {
    if ctx.depth >= MAX_RENDER_DEPTH {
        let mut out = Vec::new();
        collect_inline_flat(events, i, &mut out);
        return out;
    }
    ctx.depth += 1;
    let out = collect_inline(events, i, ctx, strong, em, strike, code, link, in_cell);
    ctx.depth -= 1;
    out
}

/// Flattens one inline context without recursing: text, code and breaks are
/// kept (styles dropped). Stops ON the matching `End`, which the caller
/// consumes exactly like [`collect_inline`] does.
pub(super) fn collect_inline_flat<'e>(
    events: &'e [Event<'static>],
    i: &mut usize,
    out: &mut Vec<Frag<'e>>,
) {
    let mut balance = 1usize;
    while *i < events.len() {
        match &events[*i] {
            Event::Start(_) => {
                balance += 1;
                *i += 1;
            }
            Event::End(_) => {
                balance -= 1;
                if balance == 0 {
                    break;
                }
                *i += 1;
            }
            Event::Text(t) => {
                out.push(make_frag(t.as_ref(), false, false, false, false, None));
                *i += 1;
            }
            Event::Code(c) => {
                out.push(make_frag(c.as_ref(), false, false, true, false, None));
                *i += 1;
            }
            Event::SoftBreak => {
                out.push(space_frag());
                *i += 1;
            }
            Event::HardBreak => {
                out.push(newline_frag());
                *i += 1;
            }
            Event::FootnoteReference(label) => {
                out.push(make_frag(
                    format!(
                        "[^{}]",
                        crate::util::truncate_chars(label, crate::config::MAX_FOOTNOTE_LABEL_CHARS)
                    ),
                    true,
                    false,
                    false,
                    false,
                    None,
                ));
                *i += 1;
            }
            _ => *i += 1,
        }
    }
}

/// Builds one inline fragment. An empty link destination is PRESERVED (it
/// marks an inert link: the source had a link, but the destination was
/// dropped), which the skip-link filter needs; `render_frag` still renders
/// it as plain text and never navigates.
/// `text` accepts anything convertible to `Cow`: borrowed event text stays
/// borrowed (no per-frame copy), rewritten fragments own their String.
pub(super) fn make_frag<'a>(
    text: impl Into<Cow<'a, str>>,
    strong: bool,
    em: bool,
    strike: bool,
    code: bool,
    link: Option<&Arc<str>>,
) -> Frag<'a> {
    Frag {
        text: text.into(),
        strong,
        em,
        strike,
        code,
        sup: false,
        link: link.cloned(),
        image: None,
        badge: None,
    }
}

/// [`make_frag`] for a footnote reference: the raised small marker that
/// links to the definition. `text` is the reference NUMBER (never the source
/// `[^label]` spelling).
pub(super) fn sup_frag(number: String, link: Option<&Arc<str>>) -> Frag<'static> {
    Frag {
        text: Cow::Owned(number),
        strong: false,
        em: false,
        strike: false,
        code: false,
        sup: true,
        link: link.cloned(),
        image: None,
        badge: None,
    }
}

/// An inline `<Badge>`: a small pill (drawn as `viewer::inline::render_badge`).
pub(super) fn badge_frag(text: String, badge: crate::viewer::inline::Badge) -> Frag<'static> {
    Frag {
        text: Cow::Owned(text),
        strong: false,
        em: false,
        strike: false,
        code: false,
        sup: false,
        link: None,
        image: None,
        badge: Some(badge),
    }
}

/// Shared empty destination for an inert link: keeps the `Some(empty)`
/// marker per fragment (the skip-link filter needs it) without allocating
/// one `Arc` per inert link event.
pub(super) fn empty_link() -> Arc<str> {
    static EMPTY: std::sync::OnceLock<Arc<str>> = std::sync::OnceLock::new();
    EMPTY.get_or_init(|| Arc::from("")).clone()
}

pub(super) fn space_frag() -> Frag<'static> {
    make_frag(" ", false, false, false, false, None)
}

pub(super) fn newline_frag() -> Frag<'static> {
    make_frag("\n", false, false, false, false, None)
}

/// One real (fetchable) image fragment. `title` is already display-bounded.
pub(super) fn real_image_frag<'a>(
    alt: String,
    strong: bool,
    em: bool,
    strike: bool,
    link: Option<&Arc<str>>,
    url: Arc<str>,
    title: Cow<'_, str>,
) -> Frag<'a> {
    Frag {
        text: alt.into(),
        strong,
        em,
        strike,
        code: false,
        sup: false,
        // Inside a link the image stays clickable.
        link: link.filter(|l| !l.is_empty()).cloned(),
        image: Some(ImageFrag {
            url,
            // Interned: `Frag` clones share the tooltip instead of copying
            // its bytes per frame.
            title: (!title.trim().is_empty()).then(|| Arc::<str>::from(title.trim())),
        }),
        badge: None,
    }
}

/// Which of two ADJACENT image URLs is the theme twin to KEEP.
///
/// Docs sites ship one logo as `logo-light.svg` + `logo-dark.svg` and let CSS
/// show the variant matching the theme; without CSS both render, so a card
/// showed two logos. A pair here means the two URLs are identical except for
/// exactly one token that is `light` vs `dark`, so unrelated icon runs are
/// never touched.
///
/// Returns `Some(keep_a)`, preferring the variant matching `dark`, or `None`
/// when the two URLs are not a theme pair. Only `.svg` URLs pair: a docs logo
/// is a vector, and this keeps a raster "light/dark preview" gallery (a real
/// pair of pictures, not one logo) untouched.
pub(super) fn theme_twin_choice(a: &str, b: &str, dark: bool) -> Option<bool> {
    if !is_svg_url(a) || !is_svg_url(b) {
        return None;
    }
    // Token-by-token comparison without allocating two `Vec<String>` per
    // adjacent image pair per frame: catalog pages used to pay O(n*m)
    // `String` allocs on every repaint.
    let mut ta = theme_token_iter(a);
    let mut tb = theme_token_iter(b);
    let mut diff: Option<(&str, &str)> = None;
    loop {
        match (ta.next(), tb.next()) {
            (Some(x), Some(y)) => {
                if !x.eq_ignore_ascii_case(y) {
                    if diff.is_some() {
                        return None; // more than one token differs: not a pair
                    }
                    diff = Some((x, y));
                }
            }
            (None, None) => break,
            _ => return None, // different token counts: not a pair
        }
    }
    let (x, y) = diff?; // identical URLs are not a pair
    let a_is_dark = if x.eq_ignore_ascii_case("light") && y.eq_ignore_ascii_case("dark") {
        false
    } else if x.eq_ignore_ascii_case("dark") && y.eq_ignore_ascii_case("light") {
        true
    } else {
        return None;
    };
    Some(a_is_dark == dark)
}

/// URL tokens split on `/ - _ .`, compared case-insensitively by the caller.
/// Returns borrowed slices (no per-token `String` per frame): catalog pages
/// with adjacent image pairs used to pay O(n*m) allocs on every repaint.
pub(super) fn theme_token_iter(url: &str) -> impl Iterator<Item = &str> + '_ {
    url.split(['/', '-', '_', '.']).filter(|s| !s.is_empty())
}

/// `true` when the URL path (query/fragment ignored) ends in `.svg`.
pub(super) fn is_svg_url(url: &str) -> bool {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    match path.len().checked_sub(4) {
        // `get` keeps a multi-byte character straddling the slice a miss
        // instead of a panic (URLs are remote input).
        Some(start) => path
            .get(start..)
            .is_some_and(|end| end.eq_ignore_ascii_case(".svg")),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badge_kinds_are_ascii_case_insensitive() {
        use crate::viewer::inline::Badge;
        assert_eq!(badge_kind("TIP"), Badge::Tip);
        assert_eq!(badge_kind("Warning"), Badge::Warning);
        assert_eq!(badge_kind("DANGER"), Badge::Caution);
        assert_eq!(badge_kind("unknown"), Badge::Neutral);
    }

    /// In-place coalescing must append the LATER fragment into the run that
    /// stays, preserving text order and style, and still keep hard breaks
    /// separate. (`dedup_by` passes its arguments in reverse slice order;
    /// this guards that contract.)
    #[test]
    fn coalesce_text_merges_in_place_and_in_order() {
        let frags = vec![
            make_frag("a", false, false, false, false, None),
            make_frag("b", true, false, false, false, None),
            make_frag("c", true, false, false, false, None),
            make_frag("\n", false, false, false, false, None),
            make_frag("d", false, false, false, false, None),
        ];
        let out = coalesce_text(frags);
        assert_eq!(out.len(), 4);
        assert_eq!(out[0].text.as_ref(), "a");
        assert_eq!(out[1].text.as_ref(), "bc");
        assert!(out[1].strong);
        assert_eq!(out[2].text.as_ref(), "\n");
        assert_eq!(out[3].text.as_ref(), "d");
    }
}
