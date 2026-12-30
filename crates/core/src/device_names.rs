// SPDX-License-Identifier: Apache-2.0

//! Two devices of one kind often have one name. The second gets ` #2`, the
//! third ` #3`, wherever devices are listed or looked for, so that a name
//! stands for one of them.

/// `name`, or the first ` #n` of it that isn't `taken`.
pub(crate) fn unique(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let mut unique = name.to_string();
    let mut n = 2;
    while taken(&unique) {
        unique = format!("{name} #{n}");
        n += 1;
    }
    unique
}

#[cfg(test)]
mod tests {
    use super::unique;

    #[test]
    fn test_later_ones_are_numbered() {
        let mut names: Vec<String> = Vec::new();
        for name in ["Mic", "Line", "Mic", "Mic #2", "Mic"] {
            names.push(unique(name, |n| names.iter().any(|known| known == n)));
        }
        assert_eq!(names, ["Mic", "Line", "Mic #2", "Mic #2 #2", "Mic #3"]);
    }
}
