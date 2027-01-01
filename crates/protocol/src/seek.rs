//! Words in a text, the way one means them: small and large letters are the same, and so are all kinds of blanks.
//! The engine counts with it what a window has not loaded, and the window shows the same places.
use std::ops::Range;

fn plain(c: char) -> char {
    match c {
        'ё' | 'Ё' => 'е',
        _ if c.is_ascii() => match c.is_ascii_whitespace() {
            true => ' ',
            false => c.to_ascii_lowercase(),
        },
        _ if c.is_whitespace() => ' ',
        _ => c.to_lowercase().next().unwrap_or(c),
    }
}
/// Where the words stand in a text, one after the other.
pub fn places(text: &str, words: &str) -> Vec<Range<usize>> {
    let want: Vec<char> = words.chars().map(plain).collect();
    let Some((first, rest)) = want.split_first() else {
        return vec![];
    };
    let mut out = vec![];
    let mut all = text.char_indices();
    while let Some((from, c)) = all.next() {
        if plain(c) != *first {
            continue;
        }
        let mut after = all.clone();
        if rest
            .iter()
            .all(|w| after.next().is_some_and(|(_, c)| plain(c) == *w))
        {
            out.push(from..after.offset());
            all = after
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found<'a>(text: &'a str, words: &str) -> Vec<&'a str> {
        places(text, words).into_iter().map(|r| &text[r]).collect()
    }
    #[test]
    fn words_are_found_as_they_are_meant() {
        assert_eq!(found("Cargo, cargo\tTEST", "cargo"), ["Cargo", "cargo"]);
        assert_eq!(found("Cargo, cargo\tTEST", "o t"), ["o\tT"]);
        assert_eq!(found("Ёлка и ёЛКИ, елка", "елк"), ["Ёлк", "ёЛК", "елк"]);
        // none in another one, and the first one that was begun may be none
        assert_eq!(found("aaaa", "aa"), ["aa", "aa"]);
        assert_eq!(found("aab", "ab"), ["ab"]);
        // letters that get longer when they are small
        assert_eq!(found("İstanbul İ", "i"), ["İ", "İ"]);
        assert!(found("a", "").is_empty() && found("", "a").is_empty());
    }
}
