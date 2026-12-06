/// The longest text VOICEPEAK accepts in one call.
pub const MAX_CHARS: usize = 140;

const SENTENCE_ENDINGS: [char; 7] = ['。', '！', '？', '.', '!', '?', '\n'];
const CLOSING_CHARS: [char; 8] = ['」', '』', '）', ')', '】', '"', '\'', '”'];
/// Endings that end a sentence wherever they appear.
const FULL_WIDTH_ENDINGS: [char; 3] = ['。', '！', '？'];
const BREAK_POINTS: [char; 5] = ['、', '，', ',', ' ', '　'];

pub fn check_text_length(text: &str) -> bool {
    text.chars().count() <= MAX_CHARS
}

/// Splits text into chunks of at most `MAX_CHARS` characters for VOICEPEAK.
///
/// Whole sentences are packed together verbatim so that VOICEPEAK reads them in one call and
/// keeps its own pauses between them; only a sentence longer than `MAX_CHARS` is split, at a comma
/// or space where possible. A line break ends a sentence, as in vvsay: a line without closing
/// punctuation gets "。" so that VOICEPEAK, which ignores line breaks, pauses there.
/// Chunks without any pronounceable characters (e.g. a lone "」") are dropped.
pub fn split_text(text: &str) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut current = String::new();

    for sentence in split_into_sentences(text) {
        for piece in split_long_sentence(&sentence) {
            if char_count(&current) + char_count(&piece) > MAX_CHARS {
                push_chunk(&mut chunks, &current);
                current.clear();
            }
            current.push_str(&piece);
        }
    }
    push_chunk(&mut chunks, &current);
    chunks
}

/// Adds a chunk without surrounding whitespace, unless it has nothing to pronounce.
fn push_chunk(chunks: &mut Vec<String>, chunk: &str) {
    let chunk = chunk.trim();
    if chunk.chars().any(char::is_alphanumeric) {
        chunks.push(chunk.to_string());
    }
}

fn char_count(text: &str) -> usize {
    text.chars().count()
}

/// Splits text into sentences, keeping closing brackets/quotes with the sentence they close.
/// Sentences are kept verbatim, except that line breaks are replaced (see `replace_line_break`).
fn split_into_sentences(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.replace("\r\n", "\n").chars().collect();
    let mut sentences = Vec::new();
    let mut current = String::new();
    let mut i = 0;

    while i < chars.len() {
        let ch = chars[i];
        current.push(ch);
        i += 1;

        if SENTENCE_ENDINGS.contains(&ch) {
            let start = i - 1;
            while i < chars.len()
                && (CLOSING_CHARS.contains(&chars[i]) || SENTENCE_ENDINGS.contains(&chars[i]))
            {
                current.push(chars[i]);
                i += 1;
            }
            if ends_sentence(&chars[start..i], chars.get(i)) {
                sentences.push(replace_line_break(&current));
                current.clear();
            }
        }
    }
    if !current.is_empty() {
        sentences.push(replace_line_break(&current));
    }
    sentences
}

/// Whether a run of sentence endings and closing brackets ends the sentence. Full-width endings
/// and line breaks always do; half-width ones only before whitespace or the end of the text, so
/// that "0.5" or "v0.9.0" is not split.
fn ends_sentence(run: &[char], next: Option<&char>) -> bool {
    run.iter()
        .any(|c| FULL_WIDTH_ENDINGS.contains(c) || *c == '\n')
        || next.is_none_or(|c| c.is_whitespace())
}

/// Removes the line breaks ending a sentence. A line that ends without punctuation gets "。", and
/// one ending with Western punctuation gets a space so that it stays apart from the next line.
fn replace_line_break(sentence: &str) -> String {
    if !sentence.contains('\n') {
        return sentence.to_string();
    }
    let mut line: String = sentence
        .chars()
        .filter(|&c| c != '\n' && c != '\r')
        .collect();
    line.truncate(line.trim_end().len());
    if !line.chars().any(char::is_alphanumeric) {
        return line;
    }
    let last = line.trim_end_matches(CLOSING_CHARS).chars().last();
    match last {
        Some('.' | '!' | '?') => line.push(' '),
        Some(c) if SENTENCE_ENDINGS.contains(&c) => {}
        _ => line.push('。'),
    }
    line
}

/// Splits a sentence longer than `MAX_CHARS` at the last comma or space before the limit, or at
/// the limit itself if there is none.
fn split_long_sentence(sentence: &str) -> Vec<String> {
    let mut pieces = Vec::new();
    let mut rest: Vec<char> = sentence.chars().collect();

    while rest.len() > MAX_CHARS {
        let cut = rest[..MAX_CHARS]
            .iter()
            .rposition(|c| BREAK_POINTS.contains(c))
            .map_or(MAX_CHARS, |i| i + 1);
        let piece: String = rest.drain(..cut).collect();
        let piece = piece.trim();
        if !piece.is_empty() {
            pieces.push(piece.to_string());
        }
        let trimmed = rest
            .iter()
            .position(|c| !c.is_whitespace())
            .unwrap_or(rest.len());
        rest.drain(..trimmed);
    }
    if !rest.is_empty() {
        pieces.push(rest.into_iter().collect());
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_text_is_one_chunk() {
        assert_eq!(
            split_text("こんにちは。元気ですか？はい！"),
            ["こんにちは。元気ですか？はい！"]
        );
        assert_eq!(split_text("こんにちは"), ["こんにちは"]);
    }

    #[test]
    fn packs_sentences_up_to_the_limit() {
        let a = format!("{}。", "あ".repeat(79));
        let b = format!("{}。", "い".repeat(59));
        let c = format!("{}。", "う".repeat(9));
        // a + b is exactly 140 characters; c goes to the next chunk.
        assert_eq!(split_text(&format!("{a}{b}{c}")), [format!("{a}{b}"), c]);
    }

    #[test]
    fn every_chunk_fits_the_limit() {
        let text = "これは長い文章のテストです、句読点で区切られています。".repeat(20);
        let chunks = split_text(&text);
        assert!(chunks.len() > 1);
        assert!(chunks.iter().all(|c| check_text_length(c)));
        assert_eq!(chunks.concat(), text);
    }

    #[test]
    fn long_sentence_is_split_at_a_comma() {
        let part = "あ".repeat(100);
        let text = format!("{part}、{part}。");
        assert_eq!(
            split_text(&text),
            [format!("{part}、"), format!("{part}。")]
        );
    }

    #[test]
    fn long_sentence_without_break_points_is_split_at_the_limit() {
        let text = "あ".repeat(300);
        let chunks = split_text(&text);
        assert_eq!(
            chunks.iter().map(|c| c.chars().count()).collect::<Vec<_>>(),
            [140, 140, 20]
        );
    }

    #[test]
    fn keeps_closing_brackets_with_sentence() {
        let sentences = split_into_sentences("彼は「行くよ。」と言った。");
        assert_eq!(sentences, ["彼は「行くよ。」", "と言った。"]);
    }

    #[test]
    fn line_breaks_end_sentences() {
        assert_eq!(split_text("一行目\n\n二行目\n"), ["一行目。二行目。"]);
        assert_eq!(
            split_text("終わり。\n「台詞」\n次"),
            ["終わり。「台詞」。次"]
        );
    }

    #[test]
    fn drops_unpronounceable_text() {
        assert!(split_text("。。」\n").is_empty());
        assert!(split_text("  \n ").is_empty());
        assert_eq!(split_text("はい。」。"), ["はい。」。"]);
    }

    #[test]
    fn single_chunk_without_line_breaks_is_unchanged() {
        for text in [
            "0.5秒待つわよ。v0.9.0です",
            "Hello. World!",
            "はい。……",
            "A.B.C",
        ] {
            assert_eq!(split_text(text), [text]);
        }
    }

    #[test]
    fn keeps_spaces_between_western_sentences() {
        assert_eq!(split_text("Hello. World!\nBye"), ["Hello. World! Bye"]);
        assert_eq!(split_text("Hello.\r\nWorld"), ["Hello. World"]);
    }

    #[test]
    fn half_width_endings_end_sentences_only_before_whitespace() {
        assert_eq!(split_into_sentences("0.5秒待つ"), ["0.5秒待つ"]);
        assert_eq!(split_into_sentences("v0.9.0です"), ["v0.9.0です"]);
        assert_eq!(split_into_sentences("e.g. これ"), ["e.g.", " これ"]);
        assert_eq!(split_into_sentences("Hello. World!"), ["Hello.", " World!"]);
        assert_eq!(
            split_into_sentences("「Yes.」と言った。次"),
            ["「Yes.」と言った。", "次"]
        );
    }

    #[test]
    fn decimal_is_not_split_across_chunks() {
        let a = format!("{}。", "あ".repeat(134));
        assert_eq!(
            split_text(&format!("{a}0.5秒です。")),
            [a, "0.5秒です。".to_string()]
        );
    }
}
