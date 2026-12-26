use serde::{Deserialize, Serialize};

/// Persist the choice separately from the language in use so that System
/// continues to follow Windows after a display language change.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum Language {
    #[default]
    #[serde(rename = "system")]
    System,
    #[serde(rename = "zh-CN")]
    Chinese,
    #[serde(rename = "en")]
    English,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub enum Locale {
    #[serde(rename = "zh-CN")]
    Chinese,
    #[default]
    #[serde(rename = "en")]
    English,
}

impl Language {
    pub fn resolve(self) -> Locale {
        match self {
            Self::Chinese => Locale::Chinese,
            Self::English => Locale::English,
            Self::System => {
                #[cfg(windows)]
                {
                    use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
                    Locale::from_lang_id(unsafe { GetUserDefaultUILanguage() })
                }
                #[cfg(not(windows))]
                Locale::English
            }
        }
    }
}

impl Locale {
    #[cfg(any(windows, test))]
    fn from_lang_id(id: u16) -> Self {
        // PRIMARYLANGID occupies the low 10 bits of a Windows LANGID.
        if id & 0x03ff == 0x04 {
            Self::Chinese
        } else {
            Self::English
        }
    }

    pub fn text<'a>(self, chinese: &'a str, english: &'a str) -> &'a str {
        match self {
            Self::Chinese => chinese,
            Self::English => english,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chinese_variants_use_simplified_chinese_and_other_languages_use_english() {
        for id in [0x0804, 0x0404, 0x0c04, 0x1004] {
            assert_eq!(Locale::from_lang_id(id), Locale::Chinese);
        }
        for id in [0x0409, 0x0809, 0x0411, 0x040c, 0] {
            assert_eq!(Locale::from_lang_id(id), Locale::English);
        }
    }
}
