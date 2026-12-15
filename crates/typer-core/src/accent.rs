//! Which characters count as an accented form of a letter: what the one exception to "no
//! rewriting" may turn a just-typed letter into (DESIGN.md §2, "Accent menu").

/// The accented forms of `letter`, or an empty string if it has none. They cover Latin-1, Latin
/// Extended-A and B and the few letters the macOS accent menu offers that don't decompose (æ, ø,
/// ß, ł, ...). All are single chars, one column wide, so replacing a letter with one never
/// changes the layout.
pub(crate) fn forms(letter: char) -> &'static str {
    match letter {
        'a' => "àáâãäåāăąǎǟǡǻȁȃȧæ",
        'A' => "ÀÁÂÃÄÅĀĂĄǍǞǠǺȀȂȦÆ",
        'c' => "çćĉċč",
        'C' => "ÇĆĈĊČ",
        'd' => "ďðđ",
        'D' => "ĎÐĐ",
        'e' => "èéêëēĕėęěȅȇȩẽ",
        'E' => "ÈÉÊËĒĔĖĘĚȄȆȨẼ",
        'g' => "ĝğġģǧǵ",
        'G' => "ĜĞĠĢǦǴ",
        'h' => "ĥȟħ",
        'H' => "ĤȞĦ",
        'i' => "ìíîïĩīĭįǐȉȋı",
        'I' => "ÌÍÎÏĨĪĬĮİǏȈȊ",
        'j' => "ĵǰ",
        'J' => "Ĵ",
        'k' => "ķǩ",
        'K' => "ĶǨ",
        'l' => "ĺļľł",
        'L' => "ĹĻĽŁ",
        'n' => "ñńņňǹŋ",
        'N' => "ÑŃŅŇǸŊ",
        'o' => "òóôõöōŏőơǒǫǭȍȏȫȭȯȱœø",
        'O' => "ÒÓÔÕÖŌŎŐƠǑǪǬȌȎȪȬȮȰŒØ",
        'r' => "ŕŗřȑȓ",
        'R' => "ŔŖŘȐȒ",
        's' => "śŝşšșß",
        'S' => "ŚŜŞŠȘẞ",
        't' => "ţťțþŧ",
        'T' => "ŢŤȚÞŦ",
        'u' => "ùúûüũūŭůűųưǔǖǘǚǜȕȗ",
        'U' => "ÙÚÛÜŨŪŬŮŰŲƯǓǕǗǙǛȔȖ",
        'w' => "ŵẁẃẅ",
        'W' => "ŴẀẂẄ",
        'y' => "ýÿŷȳỹỳ",
        'Y' => "ÝŶŸȲỸỲ",
        'z' => "źżž",
        'Z' => "ŹŻŽ",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use unicode_width::UnicodeWidthChar;

    use super::forms;

    #[test]
    fn every_form_is_one_column_of_non_whitespace() {
        for letter in ('A'..='Z').chain('a'..='z') {
            for form in forms(letter).chars() {
                assert_eq!(form.width(), Some(1), "{form}");
                assert!(form.is_alphabetic() && !form.is_ascii(), "{form}");
            }
        }
    }
}
