//! Matching of search words, shared by the history and the highlighting.

use std::ops::Range;

/// Shorter words would match almost anything when letters may be skipped.
const MIN_FUZZY: usize = 3;

/// A search. All of its words have to match, ignoring case.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    phrase: String,
    words: Vec<Vec<char>>,
}

/// How well an entry matches, best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Rank {
    Phrase,
    Words,
    /// Letters of a word were skipped: "ubclip" finds "ubuntu-clipboard".
    Fuzzy,
}

impl Query {
    pub fn new(search: &str) -> Self {
        let phrase = search.trim().to_lowercase();
        let words = phrase
            .split_whitespace()
            .map(|w| w.chars().map(fold).collect())
            .collect();
        Self { phrase, words }
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// The search in lower case, for `contains_words`.
    pub(super) fn phrase(&self) -> &str {
        &self.phrase
    }

    /// `None` when a word does not occur in `text`.
    pub(super) fn rank(&self, text: &str) -> Option<Rank> {
        if text.to_lowercase().contains(&self.phrase) {
            return Some(Rank::Phrase);
        }
        let letters = Letters::new(text);
        self.words
            .iter()
            .map(|word| {
                if letters.find(word, 0).is_some() {
                    Some(Rank::Words)
                } else {
                    letters.fuzzy(word).map(|_| Rank::Fuzzy)
                }
            })
            .try_fold(Rank::Words, |worst, rank| Some(worst.max(rank?)))
    }

    /// The parts of `text` that match, as sorted byte ranges.
    pub fn highlights(&self, text: &str) -> Vec<Range<usize>> {
        let letters = Letters::new(text);
        let mut marked = vec![false; letters.folded.len()];
        for word in &self.words {
            let mut from = 0;
            while let Some(at) = letters.find(word, from) {
                from = at + word.len();
                marked[at..from].fill(true);
            }
            if from == 0
                && let Some(positions) = letters.fuzzy(word)
            {
                for position in positions {
                    marked[position] = true;
                }
            }
        }
        let mut ranges: Vec<Range<usize>> = Vec::new();
        for (index, _) in marked.iter().enumerate().filter(|(_, m)| **m) {
            let (start, end) = (letters.offsets[index], letters.offsets[index + 1]);
            match ranges.last_mut() {
                Some(last) if last.end == start => last.end = end,
                _ => ranges.push(start..end),
            }
        }
        ranges
    }
}

/// Whether all words of a lower-case phrase occur in `text`.
pub(super) fn contains_words(text: &str, phrase: &str) -> bool {
    let text = text.to_lowercase();
    phrase.split_whitespace().all(|word| text.contains(word))
}

/// Lower case as one letter, so that positions stay comparable.
fn fold(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

struct Letters {
    folded: Vec<char>,
    /// Byte position of each letter, and the length of the text at the end.
    offsets: Vec<usize>,
}

impl Letters {
    fn new(text: &str) -> Self {
        let offsets = text.char_indices().map(|(i, _)| i);
        Self {
            folded: text.chars().map(fold).collect(),
            offsets: offsets.chain([text.len()]).collect(),
        }
    }

    fn find(&self, word: &[char], from: usize) -> Option<usize> {
        self.folded
            .get(from..)?
            .windows(word.len().max(1))
            .position(|w| w == word)
            .map(|p| p + from)
    }

    /// Finds the letters of `word` in order, close together and beginning at
    /// the start of a word. Returns the tightest match.
    fn fuzzy(&self, word: &[char]) -> Option<Vec<usize>> {
        let first = *word.first()?;
        if word.len() < MIN_FUZZY {
            return None;
        }
        let longest = word.len() * 3;
        (0..self.folded.len())
            .filter(|&i| self.folded[i] == first)
            .filter(|&i| i == 0 || !self.folded[i - 1].is_alphanumeric())
            .filter_map(|start| {
                let end = (start + longest).min(self.folded.len());
                let mut positions = vec![start];
                let mut next = start + 1;
                for letter in &word[1..] {
                    let found = self.folded[next..end].iter().position(|l| l == letter)?;
                    positions.push(next + found);
                    next += found + 1;
                }
                Some((next - start, positions))
            })
            .min_by_key(|(length, _)| *length)
            .map(|(_, positions)| positions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rank(search: &str, text: &str) -> Option<Rank> {
        Query::new(search).rank(text)
    }

    #[test]
    fn better_matches_rank_higher() {
        assert_eq!(rank("Cargo Cl", "run cargo clippy"), Some(Rank::Phrase));
        assert_eq!(rank("clippy cargo", "run cargo clippy"), Some(Rank::Words));
        assert_eq!(rank("ubclip", "ubuntu-clipboard"), Some(Rank::Fuzzy));
        assert_eq!(rank("cargo zz", "cargo clippy"), None);
        assert_eq!(rank("ÜBER", "das übersicht"), Some(Rank::Phrase));
    }

    #[test]
    fn fuzzy_matches_need_a_word_start_and_nearby_letters() {
        assert_eq!(rank("lip", "a cl-i-p"), None);
        assert_eq!(rank("cat", &format!("c{}at", " ".repeat(50))), None);
        assert_eq!(rank("ct", "cat"), None);
    }

    #[test]
    fn highlights_are_byte_ranges_of_the_original() {
        let shown = |search: &str, text: &str| -> Vec<String> {
            Query::new(search)
                .highlights(text)
                .into_iter()
                .map(|r| text[r].to_owned())
                .collect()
        };
        assert_eq!(shown("ü x", "Ü – xÜ"), ["Ü", "xÜ"]);
        assert_eq!(shown("ubclip", "ubuntu-clipboard"), ["ub", "clip"]);
        assert_eq!(shown("", "anything"), Vec::<String>::new());
        // The lower case of this letter is longer than the letter.
        assert_eq!(shown("x", "İx"), ["x"]);
    }
}
