//! Natural ("human") ordering of file names: `img2` sorts before `img10`, like Nemo and
//! Explorer do.
//!
//! Rules (checked against Nemo's and Explorer's default order):
//! - Runs of ASCII digits compare by **numeric value**, no matter how long (no overflow:
//!   we compare digit strings, not parsed integers).
//! - Everything else compares **case-insensitively** (Unicode lowercase).
//! - Ties are broken so the order is total and stable: fewer leading zeros first
//!   (`a1` < `a01`), then by exact (case-sensitive) text.

use std::cmp::Ordering;
use std::iter::Peekable;
use std::str::Chars;

/// Compares two file names naturally. Use it with `sort_by`:
///
/// ```
/// let mut names = vec!["img10.jpg", "img2.jpg", "IMG1.jpg"];
/// names.sort_by(|a, b| kinora_core::natural_sort::natural_cmp(a, b));
/// assert_eq!(names, ["IMG1.jpg", "img2.jpg", "img10.jpg"]);
/// ```
#[must_use]
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let primary = compare_chunks(a, b);
    if primary != Ordering::Equal {
        return primary;
    }
    // Same "human" key: make the order total so sorting is deterministic.
    leading_zero_count(a)
        .cmp(&leading_zero_count(b))
        .then_with(|| a.cmp(b))
}

fn compare_chunks(a: &str, b: &str) -> Ordering {
    let mut left = a.chars().peekable();
    let mut right = b.chars().peekable();
    loop {
        match (left.peek().copied(), right.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(l), Some(r)) if l.is_ascii_digit() && r.is_ascii_digit() => {
                let ord = compare_numbers(&take_digits(&mut left), &take_digits(&mut right));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(l), Some(r)) => {
                left.next();
                right.next();
                let ord = l.to_lowercase().cmp(r.to_lowercase());
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

fn take_digits(chars: &mut Peekable<Chars<'_>>) -> String {
    let mut digits = String::new();
    while let Some(c) = chars.next_if(char::is_ascii_digit) {
        digits.push(c);
    }
    digits
}

/// Compares two digit strings by value without parsing (works for any length).
fn compare_numbers(a: &str, b: &str) -> Ordering {
    let a = a.trim_start_matches('0');
    let b = b.trim_start_matches('0');
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

/// Total number of "extra" leading zeros in all digit runs, used only as a tie-breaker.
fn leading_zero_count(s: &str) -> usize {
    let mut count = 0;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_ascii_digit() {
            let mut run = String::from(c);
            run.push_str(&take_digits(&mut chars));
            let trimmed = run.trim_start_matches('0');
            let zeros = run.len() - trimmed.len();
            // "0" alone is a number, not a leading zero.
            count += if trimmed.is_empty() {
                zeros.saturating_sub(1)
            } else {
                zeros
            };
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn sorted(mut names: Vec<&str>) -> Vec<&str> {
        names.sort_by(|a, b| natural_cmp(a, b));
        names
    }

    #[test]
    fn numbers_compare_by_value() {
        assert_eq!(
            sorted(vec!["img10.jpg", "img2.jpg", "img1.jpg", "img100.jpg"]),
            ["img1.jpg", "img2.jpg", "img10.jpg", "img100.jpg"]
        );
    }

    #[test]
    fn case_insensitive() {
        assert_eq!(
            sorted(vec!["b.jpg", "A.jpg", "a2.jpg"]),
            ["A.jpg", "a2.jpg", "b.jpg"]
        );
    }

    #[test]
    fn leading_zeros_tie_break() {
        assert_eq!(sorted(vec!["a01", "a1", "a001"]), ["a1", "a01", "a001"]);
        assert_eq!(sorted(vec!["x0", "x00"]), ["x0", "x00"]);
    }

    #[test]
    fn huge_numbers_do_not_overflow() {
        let big = "photo99999999999999999999999999.jpg";
        let bigger = "photo100000000000000000000000000.jpg";
        assert_eq!(natural_cmp(big, bigger), Ordering::Less);
    }

    #[test]
    fn camera_style_names() {
        assert_eq!(
            sorted(vec![
                "IMG_20240102_9.jpg",
                "IMG_20240102_10.jpg",
                "IMG_20240101_99.jpg"
            ]),
            [
                "IMG_20240101_99.jpg",
                "IMG_20240102_9.jpg",
                "IMG_20240102_10.jpg"
            ]
        );
    }

    #[test]
    fn prefix_sorts_first_and_unicode_is_fine() {
        assert_eq!(
            sorted(vec!["abc", "ab", "Ärger", "zeta"]),
            ["ab", "abc", "zeta", "Ärger"]
        );
    }

    proptest! {
        #[test]
        fn antisymmetric(a in "\\PC{0,12}", b in "\\PC{0,12}") {
            prop_assert_eq!(natural_cmp(&a, &b), natural_cmp(&b, &a).reverse());
        }

        #[test]
        fn equal_only_when_identical(a in "\\PC{0,12}", b in "\\PC{0,12}") {
            prop_assert_eq!(natural_cmp(&a, &b) == Ordering::Equal, a == b);
        }

        #[test]
        fn transitive(a in "[a-c0-9]{0,6}", b in "[a-c0-9]{0,6}", c in "[a-c0-9]{0,6}") {
            if natural_cmp(&a, &b) != Ordering::Greater && natural_cmp(&b, &c) != Ordering::Greater {
                prop_assert_ne!(natural_cmp(&a, &c), Ordering::Greater);
            }
        }

        #[test]
        fn numeric_suffix_matches_integer_order(x in 0u64..1_000_000, y in 0u64..1_000_000) {
            let (a, b) = (format!("img{x}.jpg"), format!("img{y}.jpg"));
            prop_assert_eq!(natural_cmp(&a, &b), x.cmp(&y));
        }
    }
}
