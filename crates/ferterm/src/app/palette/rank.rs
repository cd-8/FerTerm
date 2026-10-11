//! How well what a user typed is found in a name or in a description.
//!
//! What is typed is found in a text when its characters are all there in
//! the order they were typed, with whatever else between them, and with no
//! regard to case. So `sv` is found in `split_vertical`, and so is `spvert`.
//!
//! How well it is found is a number of points, more being better. Each
//! character found earns them by where in the text it is:
//!
//! - 4 right after the character found before it, which is what typing a
//!   word, or the start of one, comes to;
//! - 3 at the very start of the text;
//! - 2 at the start of a later word, a word being letters and digits;
//! - none anywhere else.
//!
//! A character that is two of these earns the higher of the two. Where the
//! characters can be found in more than one way, the way that earns the
//! most is the one that counts, and the one whose places are told:
//! `nt` is the `n` and the `t` that start the words of `next_tab`, not the
//! `t` its first word ends with.
//!
//! The numbers are small and their order is what matters. A run of
//! characters beats the same number of scattered ones wherever they are,
//! so `ins` finds `enter_insert` before `increase_font_size`. The start of
//! the text beats the start of a later word, so `s` finds `search_next`
//! before `move_line_start`. And two starts of words beat a run of two in
//! the middle of one, so `nt` finds `new_tab` before `enter_normal`.

/// Where what was typed was found in a text, and how well.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The points earned, as the top of this file counts them.
    pub score: u32,
    /// Which characters of the text were found: one for each character
    /// looked for, counted in characters from 0, in increasing order.
    pub hits: Vec<usize>,
}

// What a character found earns by its place.
const RUN: i32 = 4;
const START: i32 = 3;
const WORD: i32 = 2;

/// What is typed as it is looked for: without blanks and without case.
pub fn query(typed: &str) -> Vec<char> {
    let seen = typed.chars().filter(|c| !c.is_whitespace());
    seen.map(fold).collect()
}

/// Looks for `query`, made by [`query`], in `text`. `None` if its
/// characters are not all in `text` in their order. A query of no
/// characters is found in any text, at no place and for no points.
///
/// This takes time and memory in step with the length of the one times the
/// length of the other.
pub fn find(query: &[char], text: &str) -> Option<Found> {
    let text: Vec<char> = text.chars().map(fold).collect();
    let (wanted, width) = (query.len(), text.len());
    if wanted > width {
        return None;
    }
    // What a character found in column `col` earns for where that is.
    let place = |col: usize| match col.checked_sub(1) {
        None => START,
        Some(before) if text[col].is_alphanumeric() && !text[before].is_alphanumeric() => WORD,
        Some(_) => 0,
    };

    // `best[row * width + col]` is the most that the characters of the
    // query up to `row` can earn with that one found in column `col`, or
    // `NOWHERE` if it cannot be found there.
    const NOWHERE: i32 = -1;
    let mut best = vec![NOWHERE; wanted * width];
    for row in 0..wanted {
        // The most that the row above earns in the columns that are not
        // right before this one: those up to two before it.
        let mut apart = NOWHERE;
        for col in row..width {
            if row > 0 && col >= 2 {
                apart = apart.max(best[(row - 1) * width + col - 2]);
            }
            if text[col] != query[row] {
                continue;
            }
            best[row * width + col] = if row == 0 {
                place(col)
            } else {
                let before = best[(row - 1) * width + col - 1];
                let run = (before != NOWHERE).then(|| before + RUN.max(place(col)));
                let gap = (apart != NOWHERE).then(|| apart + place(col));
                run.max(gap).unwrap_or(NOWHERE)
            };
        }
    }

    let Some(last) = wanted.checked_sub(1) else {
        return Some(Found {
            score: 0,
            hits: Vec::new(),
        });
    };
    // The first of the columns that earn the most, and from there back
    // through the columns that led to it.
    let ends = &best[last * width..];
    let score = *ends.iter().max().filter(|&&score| score != NOWHERE)?;
    let mut col = ends.iter().position(|&end| end == score)?;
    let mut hits = vec![col; wanted];
    for row in (1..wanted).rev() {
        let above = &best[(row - 1) * width..][..col];
        let reached = best[row * width + col];
        let run = above.last().filter(|&&before| before != NOWHERE);
        col = if run.is_some_and(|before| before + RUN.max(place(col)) == reached) {
            col - 1
        } else {
            let earned = reached - place(col);
            let apart = &above[..above.len().saturating_sub(1)];
            apart
                .iter()
                .position(|&before| before != NOWHERE && before == earned)?
        };
        hits[row - 1] = col;
    }
    Some(Found {
        score: score as u32,
        hits,
    })
}

/// A character without its case.
fn fold(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How `typed` is found in `text`: the points, and the places.
    fn found(typed: &str, text: &str) -> Option<(u32, Vec<usize>)> {
        let found = find(&query(typed), text)?;
        Some((found.score, found.hits))
    }

    fn score(typed: &str, text: &str) -> Option<u32> {
        found(typed, text).map(|(score, _)| score)
    }

    #[test]
    fn what_is_typed_is_found_where_its_characters_are_in_their_order() {
        assert_eq!(
            found("quit", "quit"),
            Some((3 + 4 + 4 + 4, vec![0, 1, 2, 3]))
        );
        assert_eq!(found("sv", "split_vertical"), Some((3 + 2, vec![0, 6])));
        assert_eq!(
            found("spvert", "split_vertical").map(|found| found.1),
            Some(vec![0, 1, 6, 7, 8, 9])
        );
        assert_eq!(found("tab", "new_tab"), Some((2 + 4 + 4, vec![4, 5, 6])));
        assert_eq!(found("z", "quit"), None);
        assert_eq!(found("tq", "quit"), None, "out of order");
        assert_eq!(found("quitt", "quit"), None, "more than is there");
        assert_eq!(found("qq", "quit"), None, "a character is found once");
    }

    #[test]
    fn each_character_earns_by_where_it_is() {
        // The start of the text, the start of a later word, and neither.
        assert_eq!(found("s", "split"), Some((3, vec![0])));
        assert_eq!(found("v", "split_vertical"), Some((2, vec![6])));
        assert_eq!(found("p", "split"), Some((0, vec![1])));
        // Right after the one before it.
        assert_eq!(found("sp", "split"), Some((3 + 4, vec![0, 1])));
        assert_eq!(found("li", "split"), Some((4, vec![2, 3])));
        assert_eq!(found("st", "split"), Some((3, vec![0, 4])));
        // The higher of the two for one that is both.
        assert_eq!(found("_v", "split_vertical"), Some((4, vec![5, 6])));
        assert_eq!(found("t_v", "split_vertical"), Some((8, vec![4, 5, 6])));
        // Words are letters and digits, whatever is between them.
        for text in ["a b", "a_b", "a-b", "a.b", "a/b", "(a)b", "a  b"] {
            assert_eq!(score("b", text), Some(2), "in `{text}`");
        }
        assert_eq!(score("b", "ab"), Some(0));
        assert_eq!(score("2", "a 2b"), Some(2));
    }

    #[test]
    fn of_several_ways_to_find_it_the_one_that_earns_most_counts() {
        // The `t` that starts a word, not the one before it.
        assert_eq!(found("nt", "next_tab"), Some((3 + 2, vec![0, 5])));
        // A run, not the first place each character is at.
        assert_eq!(found("an", "a_x_an"), Some((2 + 4, vec![4, 5])));
        assert_eq!(
            found("ins", "increase_insert"),
            Some((2 + 4 + 4, vec![9, 10, 11]))
        );
        // Of two that earn the same, the one found first.
        assert_eq!(found("a", "a_a_a"), Some((3, vec![0])));
        assert_eq!(found("ab", "x_ab_ab"), Some((2 + 4, vec![2, 3])));
        assert_eq!(found("xb", "x_ab_ab"), Some((3, vec![0, 3])));
    }

    #[test]
    fn case_and_blanks_in_what_is_typed_do_not_count() {
        let plain = found("splitv", "split_vertical");
        assert!(plain.is_some());
        for typed in ["SplitV", "SPLITV", "split v", " s p l i t\tv ", "Split V"] {
            assert_eq!(found(typed, "split_vertical"), plain, "`{typed}`");
        }
        assert_eq!(
            found("close", "Close the Tab"),
            Some((3 + 16, vec![0, 1, 2, 3, 4]))
        );
        assert_eq!(found("TAB", "close the tab"), found("tab", "Close The TAB"));
        // Nor outside ASCII.
        assert_eq!(found("éc", "École"), Some((3 + 4, vec![0, 1])));
        assert_eq!(found("ÉC", "école"), Some((3 + 4, vec![0, 1])));
    }

    #[test]
    fn places_are_counted_in_characters() {
        assert_eq!(found("界", "世界"), Some((0, vec![1])));
        assert_eq!(found("b", "é b"), Some((2, vec![2])));
        assert_eq!(query(" A\tb É "), ['a', 'b', 'é']);
    }

    #[test]
    fn nothing_typed_is_found_in_anything_for_nothing() {
        for text in ["quit", "", "a b c"] {
            assert_eq!(found("", text), Some((0, vec![])), "in `{text}`");
            assert_eq!(found("  \t", text), Some((0, vec![])));
        }
        assert_eq!(found("a", ""), None);
    }

    #[test]
    fn what_the_top_of_the_file_says_of_the_order_holds() {
        let better = |typed: &str, text: &str, than: &str| {
            let (one, other) = (score(typed, text), score(typed, than));
            assert!(
                one > other && other.is_some(),
                "`{typed}`: {one:?} in `{text}`, {other:?} in `{than}`"
            );
        };
        better("ins", "enter_insert", "increase_font_size");
        better("s", "search_next", "move_line_start");
        better("nt", "new_tab", "enter_normal");
        better("sp", "split_vertical", "search_previous");
        better("next", "next_tab", "search_next");
        better("fs", "reset_font_size", "focus_pane_left");
        better("st", "move_line_start", "paste");
        better("it", "quit", "increase_font_size");
    }

    #[test]
    fn the_places_told_are_places_of_the_characters_typed() {
        let texts = [
            "split_vertical",
            "scroll_half_page_down",
            "Move the cursor to the start of the next word",
            "aaaa_aaaa aaaa",
            "abcabcabc",
            "x",
        ];
        let typed = [
            "a", "aa", "aaa", "abc", "sv", "ce", "tt", "the next", "cab", "xx", "ooo",
        ];
        for text in texts {
            let chars: Vec<char> = text.chars().map(fold).collect();
            for typed in typed {
                let wanted = query(typed);
                let Some(found) = find(&wanted, text) else {
                    // Then it is not there, in whatever way it is looked for.
                    let mut rest = chars.iter();
                    let there = wanted.iter().all(|c| rest.any(|other| other == c));
                    assert!(!there, "`{typed}` is in `{text}`");
                    continue;
                };
                assert_eq!(found.hits.len(), wanted.len());
                assert!(found.hits.is_sorted_by(|a, b| a < b), "{found:?}");
                let at: Vec<char> = found.hits.iter().map(|&hit| chars[hit]).collect();
                assert_eq!(at, wanted, "`{typed}` in `{text}`");

                // And the points are those that these places earn.
                let mut earned = 0;
                for (index, &hit) in found.hits.iter().enumerate() {
                    let run = index > 0 && found.hits[index - 1] + 1 == hit;
                    let start = hit == 0;
                    let word = hit > 0
                        && chars[hit].is_alphanumeric()
                        && !chars[hit - 1].is_alphanumeric();
                    earned += match (run, start, word) {
                        (true, _, _) => 4,
                        (_, true, _) => 3,
                        (_, _, true) => 2,
                        _ => 0,
                    };
                }
                assert_eq!(found.score, earned, "`{typed}` in `{text}`: {found:?}");
            }
        }
    }

    #[test]
    fn long_texts_and_long_queries_are_looked_through_all_the_same() {
        let text = "ab ".repeat(3000);
        let found = find(&query(&"ab".repeat(30)), &text).unwrap();
        assert_eq!(found.hits.len(), 60);
        // Every pair is a run that starts a word.
        assert_eq!(found.score, 3 + 4 + 29 * (2 + 4));
        // What is longer than the text is not in it, and that is seen at
        // once, however long it is.
        assert_eq!(find(&query(&"a".repeat(1_000_000)), "aaa"), None);
        assert_eq!(find(&query("aaaa"), "aaa"), None);
    }
}
