//! Several prompt snippets in one prompt file (AG-13).
//!
//! Each enabled prompt is written between
//! `<!-- cc-switch:begin <id> -->` and `<!-- cc-switch:end <id> -->`. Text
//! outside the markers belongs to the user and is kept byte for byte. The
//! blocks stay where the first one was; a file without blocks gets them at
//! the top, followed by one blank line when there is other text (that line is
//! removed again with the last block).

const BEGIN: &str = "<!-- cc-switch:begin ";
const END: &str = "<!-- cc-switch:end ";
const CLOSE: &str = " -->";

pub fn begin_marker(id: &str) -> String {
    format!("{BEGIN}{id}{CLOSE}")
}

pub fn end_marker(id: &str) -> String {
    format!("{END}{id}{CLOSE}")
}

pub fn has_markers(text: &str) -> bool {
    text.contains(BEGIN) && text.contains(END)
}

/// Remove every complete block (and the line break after its end marker).
/// Returns the remaining text and where the first block started.
fn remove_blocks(text: &str) -> (String, Option<usize>) {
    let mut out = String::with_capacity(text.len());
    let mut first = None;
    let mut rest = text;
    loop {
        let Some(b) = rest.find(BEGIN) else {
            out.push_str(rest);
            break;
        };
        let after_begin = &rest[b + BEGIN.len()..];
        let Some(close) = after_begin.find(CLOSE) else {
            out.push_str(rest);
            break;
        };
        let id = &after_begin[..close];
        let end_marker = end_marker(id);
        let Some(e) = rest[b..].find(&end_marker) else {
            // Unterminated block: leave it as user text.
            out.push_str(&rest[..b + BEGIN.len()]);
            rest = after_begin;
            continue;
        };
        let mut stop = b + e + end_marker.len();
        if rest[stop..].starts_with("\r\n") {
            stop += 2;
        } else if rest[stop..].starts_with('\n') {
            stop += 1;
        }
        // The blank line between two blocks belongs to the blocks.
        if rest[stop..].starts_with(&format!("\n{BEGIN}")) {
            stop += 1;
        } else if rest[stop..].starts_with(&format!("\r\n{BEGIN}")) {
            stop += 2;
        }
        out.push_str(&rest[..b]);
        if first.is_none() {
            first = Some(out.len());
        }
        rest = &rest[stop..];
    }
    (out, first)
}

/// Text outside the managed blocks (with the separator line removed).
pub fn user_text(text: &str) -> String {
    let (mut rest, first) = remove_blocks(text);
    if first == Some(0) && rest.starts_with('\n') {
        rest.remove(0);
    }
    rest
}

fn render_blocks(blocks: &[(String, String)]) -> String {
    let mut out = String::new();
    for (i, (id, content)) in blocks.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(&begin_marker(id));
        out.push('\n');
        out.push_str(content.trim_end_matches(['\n', '\r']));
        out.push('\n');
        out.push_str(&end_marker(id));
        out.push('\n');
    }
    out
}

/// The file with `blocks` (id, rendered content) in place of the current
/// managed blocks.
pub fn compose(current: &str, blocks: &[(String, String)]) -> String {
    let (mut rest, first) = remove_blocks(current);
    let at = match first {
        Some(0) | None => {
            if first == Some(0) && rest.starts_with('\n') {
                rest.remove(0);
            }
            0
        }
        Some(pos) => pos,
    };
    if blocks.is_empty() {
        return rest;
    }
    let rendered = render_blocks(blocks);
    if at == 0 {
        if rest.is_empty() {
            rendered
        } else {
            format!("{rendered}\n{rest}")
        }
    } else {
        format!("{}{rendered}{}", &rest[..at], &rest[at..])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(id: &str, c: &str) -> (String, String) {
        (id.to_string(), c.to_string())
    }

    #[test]
    fn user_text_survives_enable_and_disable() {
        for original in ["", "My notes\n", "My notes", "\n# Title\n\nbody\n\n"] {
            let one = compose(original, &[b("a", "Be brief.")]);
            assert!(one
                .starts_with("<!-- cc-switch:begin a -->\nBe brief.\n<!-- cc-switch:end a -->\n"));
            assert_eq!(user_text(&one), original);
            let two = compose(&one, &[b("a", "Be brief."), b("b", "Use Rust.\n")]);
            assert_eq!(user_text(&two), original);
            assert!(
                two.contains("<!-- cc-switch:end a -->\n\n<!-- cc-switch:begin b -->\nUse Rust.\n")
            );
            let back = compose(&two, &[b("b", "Use Rust.")]);
            assert_eq!(user_text(&back), original);
            assert_eq!(compose(&back, &[]), original, "all disabled: {original:?}");
        }
    }

    #[test]
    fn blocks_moved_by_the_user_stay_in_place() {
        let text = "Intro\n\n<!-- cc-switch:begin a -->\nold\n<!-- cc-switch:end a -->\nOutro\n";
        let next = compose(text, &[b("a", "new"), b("c", "more")]);
        assert_eq!(
            next,
            "Intro\n\n<!-- cc-switch:begin a -->\nnew\n<!-- cc-switch:end a -->\n\n<!-- cc-switch:begin c -->\nmore\n<!-- cc-switch:end c -->\nOutro\n"
        );
        assert_eq!(compose(&next, &[]), "Intro\n\nOutro\n");
    }

    #[test]
    fn unterminated_markers_are_user_text() {
        let text = "<!-- cc-switch:begin x -->\nno end\n";
        assert!(has_markers(&compose(text, &[b("a", "A")])));
        assert_eq!(user_text(&compose(text, &[b("a", "A")])), text);
    }
}
