use std::ops::Range;

use crate::store::Message;

pub fn splice_range(old: &[Message], new: &[Message]) -> (Range<usize>, usize) {
    let prefix = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let suffix = old[prefix..]
        .iter()
        .rev()
        .zip(new[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    (prefix..old.len() - suffix, new.len() - suffix - prefix)
}

pub fn links(text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    for word in text.split_whitespace() {
        if word.starts_with("https://") || word.starts_with("http://") {
            let start = word.as_ptr() as usize - text.as_ptr() as usize;
            let word = word.trim_end_matches(['.', ',', ')', '!', '?', ';', ':', '"']);
            ranges.push(start..start + word.len());
        }
    }
    ranges
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(id: &str) -> Message {
        Message { id: id.into(), ..Default::default() }
    }

    #[test]
    fn splices_the_smallest_range() {
        let old = [message("b")];
        let new = [message("a"), message("b")];
        assert_eq!(splice_range(&old, &new), (0..0, 1));
        assert_eq!(splice_range(&new, &new), (2..2, 0));
        assert_eq!(splice_range(&new, &old), (0..1, 0));
    }

    #[test]
    fn finds_links() {
        let text = "zażółć https://a.pl/x, file://c http://b.pl";
        let found: Vec<_> = links(text).into_iter().map(|r| &text[r]).collect();
        assert_eq!(found, ["https://a.pl/x", "http://b.pl"]);
    }
}
