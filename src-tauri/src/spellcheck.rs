//! Native Windows Spell Checker via COM `ISpellCheckerFactory` (`Win32_Globalization`).

use crate::ipc::SpellingView;
use crate::settings::Settings;

/// Lists BCP-47 languages installed in Windows' native Spell Checker.
pub fn available_languages() -> Vec<String> {
    #[cfg(windows)]
    {
        use windows::Win32::Globalization::{ISpellCheckerFactory, SpellCheckerFactory};
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER,
            COINIT_APARTMENTTHREADED,
        };
        use windows_core::PWSTR;

        let mut langs = Vec::new();
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let Ok(factory): Result<ISpellCheckerFactory, _> =
                CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER)
            else {
                return langs;
            };
            let Ok(enum_str) = factory.SupportedLanguages() else {
                return langs;
            };
            let mut ptrs = [PWSTR::null(); 16];
            loop {
                let mut fetched = 0u32;
                let hr = enum_str.Next(&mut ptrs, Some(&mut fetched));
                for p in ptrs.iter().take(fetched as usize) {
                    if let Ok(s) = p.to_string() {
                        if !s.is_empty() {
                            langs.push(s);
                        }
                    }
                    CoTaskMemFree(Some(p.0 as *const _));
                }
                if hr.is_err() || fetched == 0 {
                    break;
                }
            }
        }
        langs.sort();
        langs.dedup();
        langs
    }

    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

pub fn spelling_view(settings: &Settings) -> SpellingView {
    let available = available_languages();
    if !settings.spell_check {
        return SpellingView {
            available,
            active: Vec::new(),
        };
    }
    let mut active: Vec<String> = settings
        .spell_check_languages
        .iter()
        .filter_map(|want| {
            available
                .iter()
                .find(|a| a.eq_ignore_ascii_case(want))
                .cloned()
        })
        .collect();
    if active.is_empty() {
        if let Some(en) = available.iter().find(|a| a.eq_ignore_ascii_case("en-US")) {
            active.push(en.clone());
        } else if let Some(first) = available.first() {
            active.push(first.clone());
        }
    }
    SpellingView { available, active }
}

/// Checks whether `word` is misspelled and, if so, returns `Some(suggestions)`.
/// Returns `None` when the word is spelled correctly.
pub fn check_and_suggest(word: &str, languages: &[String]) -> Option<Vec<String>> {
    #[cfg(windows)]
    {
        use windows::Win32::Globalization::{ISpellCheckerFactory, ISpellingError, SpellCheckerFactory};
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER,
            COINIT_APARTMENTTHREADED,
        };
        use windows_core::{HSTRING, PWSTR};

        let trimmed = word.trim();
        if trimmed.len() < 2 || trimmed.len() > 100 || !trimmed.chars().any(|c| c.is_alphabetic()) {
            return None;
        }
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let factory: ISpellCheckerFactory =
                CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let target_lang = languages.first().map(|s| s.as_str()).unwrap_or("en-US");
            let checker = factory.CreateSpellChecker(&HSTRING::from(target_lang)).ok()?;
            let errors = checker.Check(&HSTRING::from(trimmed)).ok()?;
            let mut first_err: Option<ISpellingError> = None;
            if errors.Next(&mut first_err).is_err() || first_err.is_none() {
                return None;
            }
            let mut out = Vec::new();
            if let Ok(enum_sugg) = checker.Suggest(&HSTRING::from(trimmed)) {
                let mut ptrs = [PWSTR::null(); 8];
                let mut fetched = 0u32;
                if enum_sugg.Next(&mut ptrs, Some(&mut fetched)).is_ok() {
                    for p in ptrs.iter().take(fetched as usize) {
                        if let Ok(s) = p.to_string() {
                            if !s.is_empty() {
                                out.push(s);
                            }
                        }
                        CoTaskMemFree(Some(p.0 as *const _));
                    }
                }
            }
            Some(out)
        }
    }

    #[cfg(not(windows))]
    {
        let _ = (word, languages);
        None
    }
}

pub fn add_word_to_dictionary(word: &str, languages: &[String]) -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::Globalization::{ISpellCheckerFactory, SpellCheckerFactory};
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
        };
        use windows_core::HSTRING;

        let trimmed = word.trim();
        if trimmed.is_empty() || trimmed.len() > 200 {
            return false;
        }
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let Ok(factory): Result<ISpellCheckerFactory, _> =
                CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER)
            else {
                return false;
            };
            let target_lang = languages.first().map(|s| s.as_str()).unwrap_or("en-US");
            let Ok(checker) = factory.CreateSpellChecker(&HSTRING::from(target_lang)) else {
                return false;
            };
            checker.Add(&HSTRING::from(trimmed)).is_ok()
        }
    }

    #[cfg(not(windows))]
    {
        let _ = (word, languages);
        false
    }
}

pub fn remove_word_from_dictionary(word: &str, languages: &[String]) -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::Globalization::{ISpellChecker2, ISpellCheckerFactory, SpellCheckerFactory};
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
        };
        use windows_core::{Interface, HSTRING};

        let trimmed = word.trim();
        if trimmed.is_empty() || trimmed.len() > 200 {
            return false;
        }
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let Ok(factory): Result<ISpellCheckerFactory, _> =
                CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER)
            else {
                return false;
            };
            let target_lang = languages.first().map(|s| s.as_str()).unwrap_or("en-US");
            let Ok(checker) = factory.CreateSpellChecker(&HSTRING::from(target_lang)) else {
                return false;
            };
            let Ok(checker2) = checker.cast::<ISpellChecker2>() else {
                return false;
            };
            checker2.Remove(&HSTRING::from(trimmed)).is_ok()
        }
    }

    #[cfg(not(windows))]
    {
        let _ = (word, languages);
        false
    }
}
