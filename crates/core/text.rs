//! Interface languages.

/// A language the interface is written in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Language {
    /// Turkish.
    #[default]
    Turkish,
    /// English.
    English,
}

impl Language {
    /// Pick a language from a list of preferred locale names such as `tr-TR`.
    /// Everything except Turkish falls back to English.
    pub fn from_locales<'a>(locales: impl IntoIterator<Item = &'a str>) -> Self {
        let turkish = locales
            .into_iter()
            .next()
            .and_then(|name| name.split(['-', '_']).next())
            .is_some_and(|code| code.eq_ignore_ascii_case("tr"));
        if turkish {
            Self::Turkish
        } else {
            Self::English
        }
    }
}

/// A phrase in every supported language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Text {
    /// Turkish wording.
    pub tr: &'static str,
    /// English wording.
    pub en: &'static str,
}

impl Text {
    /// Pair two translations.
    pub const fn new(tr: &'static str, en: &'static str) -> Self {
        Self { tr, en }
    }

    /// The wording for a language.
    pub const fn get(self, language: Language) -> &'static str {
        match language {
            Language::Turkish => self.tr,
            Language::English => self.en,
        }
    }
}

/// One line of readable text, for names the user types.
pub fn clean_name(name: &str) -> String {
    let words: Vec<_> = name
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .collect();
    words.join(" ").chars().take(60).collect()
}

/// Text for a search that ignores case and accents, so that “ilk ucte” finds
/// “İlk üçte bir”. All forms of the letter i are the same.
pub fn folded(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        // Accents that are characters of their own.
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| match c {
            'â' | 'à' | 'á' | 'ä' => 'a',
            'ç' => 'c',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'ğ' => 'g',
            'ı' | 'î' | 'í' | 'ï' => 'i',
            'ö' | 'ô' | 'ó' => 'o',
            'ş' => 's',
            'ü' | 'û' | 'ú' => 'u',
            c => c,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_one_line_of_reasonable_length() {
        assert_eq!(clean_name("  İş \n\t günü "), "İş günü");
        assert_eq!(clean_name("\u{7}"), "");
        assert_eq!(clean_name(&"ş".repeat(100)).chars().count(), 60);
    }

    #[test]
    fn searching_ignores_case_and_accents() {
        for same in [
            "İLK ÜÇTE BİR",
            "ilk üçte bir",
            "ILK UCTE BIR",
            "ılk ücte bır",
        ] {
            assert_eq!(folded(same), "ilk ucte bir", "{same}");
        }
        // The same letters, taken apart as file names have them.
        assert_eq!(folded("I\u{307}s\u{327} gu\u{308}nu\u{308}"), "is gunu");
        assert_eq!(folded("İş günü"), "is gunu");
        assert_eq!(folded("⌃⌥← 2/3"), "⌃⌥← 2/3");
    }

    #[test]
    fn only_the_first_locale_decides() {
        assert_eq!(Language::from_locales(["tr-TR", "en"]), Language::Turkish);
        assert_eq!(Language::from_locales(["TR"]), Language::Turkish);
        assert_eq!(Language::from_locales(["en-TR", "tr"]), Language::English);
        assert_eq!(Language::from_locales(["trv"]), Language::English);
        assert_eq!(Language::from_locales([]), Language::English);
    }
}
