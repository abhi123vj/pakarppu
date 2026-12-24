//! What the list holds for each row.

use std::{ops::Range, rc::Rc};

use pakarppu::history::{Entry, Query};

/// Sections of the list, in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    Results,
    Pinned,
    Today,
    Yesterday,
    Earlier,
}

impl Group {
    pub fn title(self) -> &'static str {
        match self {
            Self::Results => "Results",
            Self::Pinned => "Pinned",
            Self::Today => "Today",
            Self::Yesterday => "Yesterday",
            Self::Earlier => "Earlier",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub entry: Entry,
    pub group: Group,
    /// The search that found it, for highlighting.
    pub query: Rc<Query>,
}

/// The part of `old` to replace and the part of `new` to put there. Rows
/// outside of it are kept, which saves drawing them again.
pub fn difference<T: PartialEq>(old: &[T], new: &[T]) -> (Range<usize>, Range<usize>) {
    let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let end = old[start..]
        .iter()
        .rev()
        .zip(new[start..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    (start..old.len() - end, start..new.len() - end)
}

#[cfg(test)]
mod tests {
    use super::difference;

    #[test]
    fn only_the_changed_part_is_replaced() {
        assert_eq!(difference(&[1, 2, 3], &[9, 1, 2, 3]), (0..0, 0..1));
        assert_eq!(difference(&[1, 2, 3], &[1, 3]), (1..2, 1..1));
        assert_eq!(difference(&[1, 2, 3], &[3, 1, 2]), (0..3, 0..3));
        assert_eq!(difference(&[1, 1], &[1, 1, 1]), (2..2, 2..3));
        assert_eq!(difference(&[1, 2], &[1, 2]), (2..2, 2..2));
        assert_eq!(difference(&[], &[1]), (0..0, 0..1));
    }
}
