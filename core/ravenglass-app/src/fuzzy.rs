//! Finding by a few letters, in order but not side by side.

/// How well `query` (lowercase, no spaces) fits `text`; `None`: not at all.
/// Beginnings of words and of the file's name are worth more, holes cost.
pub fn score(query: &[char], text: &str) -> Option<i32> {
    if query.is_empty() {
        return Some(0);
    }
    let name = text.rfind('/').map_or(0, |i| i + 1);
    // Whole in the name, whole anywhere, then letter by letter.
    let letters = |from: usize| -> Option<i32> {
        let mut want = query.iter();
        let mut next = want.next();
        let (mut total, mut run, mut hole, mut last) = (0, 0, 0, '/');
        for (i, c) in text[from..].char_indices() {
            let Some(q) = next else { break };
            let low = if c.is_ascii() { c.to_ascii_lowercase() } else { c.to_lowercase().next().unwrap_or(c) };
            if low == *q {
                let begins = !last.is_alphanumeric() || (c.is_uppercase() && last.is_lowercase());
                run += 1;
                total += 4 + run * 3 + if begins { 12 } else { 0 } + if from + i == name { 10 } else { 0 };
                total -= hole.min(6);
                hole = 0;
                next = want.next();
            } else {
                run = 0;
                hole += 1;
            }
            last = c;
        }
        next.is_none().then_some(total)
    };
    let short = |s: i32| s * 16 - (text.len() as i32).min(400) / 4;
    match letters(name) {
        Some(s) => Some(short(s) + 400),
        None => letters(0).map(short),
    }
}

/// The letters of a query.
pub fn letters(query: &str) -> Vec<char> {
    query.to_lowercase().chars().filter(|c| !c.is_whitespace()).collect()
}

/// The best `most` of `items`, best first; among equals the earlier wins.
pub fn best<'a, T>(query: &str, items: impl Iterator<Item = (&'a str, T)>, most: usize) -> Vec<T> {
    let q = letters(query);
    let mut found: Vec<(i32, usize, T)> = items.enumerate().filter_map(|(i, (text, item))| score(&q, text).map(|s| (s, i, item))).collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    found.truncate(most);
    found.into_iter().map(|f| f.2).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_come_before_folders_and_beginnings_before_middles() {
        let files = ["app/view/list.rs", "app/src/view.rs", "review/a.rs", "app/overview.rs"];
        let found = best("view", files.iter().map(|f| (*f, *f)), 9);
        assert_eq!(found[0], "app/src/view.rs");
        assert_eq!(found[1], "app/overview.rs");
        assert_eq!(best("asv", files.iter().map(|f| (*f, *f)), 9), ["app/src/view.rs"]);
        assert!(best("zz", files.iter().map(|f| (*f, *f)), 9).is_empty());
    }
}
