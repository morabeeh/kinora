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
    // Works on byte offsets so digit runs are borrowed slices, never allocated strings:
    // sorting is O(n log n) calls, so this is the hot loop of every folder sort.
    let (mut left, mut right) = (a, b);
    loop {
        // Fast path: skip the common case-insensitive ASCII prefix byte by byte.
        let same = left
            .bytes()
            .zip(right.bytes())
            .take_while(|(l, r)| l.is_ascii() && !l.is_ascii_digit() && l.eq_ignore_ascii_case(r))
            .count();
        // `same` bytes are ASCII in both, so these are char boundaries.
        left = left.get(same..).unwrap_or_default();
        right = right.get(same..).unwrap_or_default();
        let (Some(l), Some(r)) = (left.chars().next(), right.chars().next()) else {
            return left.is_empty().cmp(&right.is_empty()).reverse();
        };
        if l.is_ascii_digit() && r.is_ascii_digit() {
            let (l_digits, l_rest) = split_digits(left);
            let (r_digits, r_rest) = split_digits(right);
            let ord = compare_numbers(l_digits, r_digits);
            if ord != Ordering::Equal {
                return ord;
            }
            (left, right) = (l_rest, r_rest);
        } else {
            let ord = if l.is_ascii() && r.is_ascii() {
                l.to_ascii_lowercase().cmp(&r.to_ascii_lowercase())
            } else {
                l.to_lowercase().cmp(r.to_lowercase())
            };
            if ord != Ordering::Equal {
                return ord;
            }
            left = left.get(l.len_utf8()..).unwrap_or_default();
            right = right.get(r.len_utf8()..).unwrap_or_default();
        }
    }
}

/// Splits a leading run of ASCII digits off `s` (digits are one byte each in UTF-8).
fn split_digits(s: &str) -> (&str, &str) {
    let end = s.bytes().take_while(u8::is_ascii_digit).count();
    s.split_at_checked(end).unwrap_or((s, ""))
}

/// Compares two digit strings by value without parsing (works for any length).
fn compare_numbers(a: &str, b: &str) -> Ordering {
    let a = a.trim_start_matches('0');
    let b = b.trim_start_matches('0');
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

/// Total number of "extra" leading zeros in all digit runs, used only as a tie-breaker.
fn leading_zero_count(s: &str) -> usize {
    let mut count = 0usize;
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        if c.is_ascii_digit() {
            let (run, after) = split_digits(rest);
            let trimmed = run.trim_start_matches('0');
            let zeros = run.len().saturating_sub(trimmed.len());
            // "0" alone is a number, not a leading zero.
            count = count.saturating_add(if trimmed.is_empty() {
                zeros.saturating_sub(1)
            } else {
                zeros
            });
            rest = after;
        } else {
            rest = rest.get(c.len_utf8()..).unwrap_or_default();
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

    /// The original (allocating) implementation, kept as the specification the fast one
    /// must match exactly (CORE-01).
    fn reference_cmp(a: &str, b: &str) -> Ordering {
        fn take(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
            let mut digits = String::new();
            while let Some(c) = chars.next_if(char::is_ascii_digit) {
                digits.push(c);
            }
            digits
        }
        let (mut left, mut right) = (a.chars().peekable(), b.chars().peekable());
        let primary = loop {
            match (left.peek().copied(), right.peek().copied()) {
                (None, None) => break Ordering::Equal,
                (None, Some(_)) => break Ordering::Less,
                (Some(_), None) => break Ordering::Greater,
                (Some(l), Some(r)) if l.is_ascii_digit() && r.is_ascii_digit() => {
                    let ord = compare_numbers(&take(&mut left), &take(&mut right));
                    if ord != Ordering::Equal {
                        break ord;
                    }
                }
                (Some(l), Some(r)) => {
                    left.next();
                    right.next();
                    let ord = l.to_lowercase().cmp(r.to_lowercase());
                    if ord != Ordering::Equal {
                        break ord;
                    }
                }
            }
        };
        primary
            .then_with(|| leading_zero_count(a).cmp(&leading_zero_count(b)))
            .then_with(|| a.cmp(b))
    }

    /// Digits, ASCII letters in both cases, separators, and the Unicode troublemakers:
    /// dotted/dotless i, sharp s, Kelvin sign, final sigma, Arabic-Indic and mathematical
    /// digits, a combining accent, emoji, an RTL mark and Hebrew.
    const HOSTILE: &str = "[0-9aAbB.\\-_ İıiIßẞ\u{212A}kΣσς٠١٢𝟘𝟙é\u{301}e😀\u{200F}\u{5d0}]{0,10}";

    #[test]
    fn hostile_names_sort_without_panicking() {
        let mut names = vec![
            "",
            ".",
            "..hidden",
            ".hidden",
            "a",
            "A",
            "\u{212A}",
            "k",
            "K",
            "İstanbul",
            "istanbul",
            "😀1",
            "😀01",
            "😀",
            "\u{5d0}\u{5d1}2.jpg",
            "\u{5d0}\u{5d1}10.jpg",
        ];
        let long = "x".repeat(4096) + "9";
        names.push(&long);
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(names.first(), Some(&""));
        assert!(
            names
                .windows(2)
                .all(|w| natural_cmp(w[0], w[1]) == Ordering::Less)
        );
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2000))]
        #[test]
        fn matches_the_reference(a in HOSTILE, b in HOSTILE) {
            prop_assert_eq!(natural_cmp(&a, &b), reference_cmp(&a, &b), "{:?} vs {:?}", a, b);
        }

        #[test]
        fn transitive_with_hostile_names(a in HOSTILE, b in HOSTILE, c in HOSTILE) {
            // Rust's sort may panic on a comparator that is not a total order, so this is
            // a "no panic on a hostile folder" test, not just a nicety.
            if natural_cmp(&a, &b) == Ordering::Less && natural_cmp(&b, &c) == Ordering::Less {
                prop_assert_eq!(natural_cmp(&a, &c), Ordering::Less, "{:?} {:?} {:?}", a, b, c);
            }
        }

        #[test]
        fn sorted_lists_are_ordered(mut v in prop::collection::vec(HOSTILE, 0..40)) {
            v.sort_by(|a, b| natural_cmp(a, b));
            prop_assert!(v.windows(2).all(|w| natural_cmp(&w[0], &w[1]) != Ordering::Greater));
        }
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
