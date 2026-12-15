//! Bound the preview and turn GitHub's generated release notes into plain lines.
//! Only the tag is used to build the separate "View on GitHub" action.
const BYTES: usize = 4096;
const LINES: usize = 24;
const CHARS: usize = 320;

pub fn highlights(body: &str) -> Vec<String> {
    let mut budget = BYTES;
    let mut lines = Vec::new();
    for line in body.lines().take(128) {
        let line = line.trim();
        if line.starts_with("## New Contributors") || line.starts_with("**Full Changelog") {
            break;
        }
        if line.starts_with(['#', '<']) || line.starts_with("```") {
            continue;
        }
        let text = plain(line);
        if text.is_empty() || lines.contains(&text) {
            continue;
        }
        if text.len() > budget || lines.len() == LINES {
            break;
        }
        budget -= text.len();
        lines.push(text);
    }
    lines
}

fn plain(line: &str) -> String {
    let line = line.trim_start_matches(['-', '*', '+', '•', ' ']);
    let line = line.split_once(" by @").map_or(line, |(title, _)| title);
    let mut text = String::new();
    let mut link = false;
    for c in line.chars().take(2048) {
        if link {
            link = c != ')';
        } else if c == '(' && text.ends_with(']') {
            text.pop();
            link = true;
        } else if printable(c) && !['`', '*', '['].contains(&c) {
            text.push(c);
        }
    }
    let text = text
        .split_whitespace()
        .filter(|w| !w.starts_with("https://") && !w.starts_with("http://"))
        .collect::<Vec<_>>()
        .join(" ");
    let mut result: String = text.chars().take(CHARS).collect();
    if result.len() < text.len() {
        result.push('…');
    }
    result
}

fn printable(c: char) -> bool {
    !c.is_control()
        && !('\u{200b}'..='\u{200f}').contains(&c)
        && !('\u{2028}'..='\u{202e}').contains(&c)
        && !('\u{2060}'..='\u{206f}').contains(&c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn only_display_text_from_the_release() {
        let body = "## What's Changed\r\n* Fix **focus** by @dev in https://github.com/x/y/pull/2\n\
            - Read [the guide](https://example.org)\n\
            <script>bad</script>\n\u{202e}Fix focus\n\
            ## New Contributors\n* A new developer\n**Full Changelog**: https://other";
        assert_eq!(highlights(body), ["Fix focus", "Read the guide"]);
        assert!(highlights("**Full Changelog**: https://other").is_empty());
        assert!(highlights("## Notes\nhttps://other").is_empty());
    }

    proptest! {
        #[test]
        fn the_preview_is_bounded(s in ".{0,500}") {
            let lines = highlights(&format!("{s}\n").repeat(150));
            prop_assert!(lines.len() <= LINES);
            prop_assert!(lines.iter().map(String::len).sum::<usize>() <= BYTES);
            for line in lines {
                prop_assert!(line.chars().count() <= CHARS + 1);
                prop_assert!(line.chars().all(printable));
            }
        }
    }
}
