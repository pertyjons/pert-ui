use super::*;

#[test]
fn locales_format_and_parse_round_trip() {
    let swedish = NumberLocale::new(',', Some(' ')).unwrap();
    for value in [0.0, -0.5, 1234.5, -1_234_567.125, 999.0, 1000.0] {
        let text = swedish.format_decimal(value, None);
        assert_eq!(swedish.parse_decimal(&text), Ok(value), "{text}");
    }
    assert_eq!(swedish.format_integer(-1_234_567), "-1 234 567");
    assert_eq!(swedish.parse_integer("\u{2212}1 234"), Ok(-1234));
    assert_eq!(swedish.parse_integer("1\u{202f}234"), Ok(1234));
    assert_eq!(swedish.format_decimal(1234.0, Some(2)), "1 234,00");
    let german = NumberLocale::new(',', Some('.')).unwrap();
    assert_eq!(german.parse_decimal("1.234,5"), Ok(1234.5));
    assert_eq!(german.format_decimal(1234.5, Some(1)), "1.234,5");
    assert_eq!(
        NumberLocale::default().format_decimal(1234.5, None),
        "1234.5"
    );
}

#[test]
fn locales_refuse_ambiguous_text_and_separators() {
    let english = NumberLocale::new('.', Some(',')).unwrap();
    for text in [
        "12,34.5", "1,2345", ",123", "1.2.3", "1e3", "", "-", "1,234,", "inf", "1 234",
    ] {
        assert_eq!(
            english.parse_decimal(text),
            Err(NumberInputError::InvalidNumber),
            "{text}"
        );
    }
    assert_eq!(
        english.parse_integer("1.5"),
        Err(NumberInputError::InvalidNumber)
    );
    assert_eq!(english.parse_decimal(" +1,234.5 "), Ok(1234.5));
    assert_eq!(
        NumberLocale::new(',', Some(',')),
        Err(NumberLocaleError::SameSeparators {
            decimal: ',',
            grouping: ','
        })
    );
    // Grouping accepts every space, so no space may separate decimals
    // beside a space grouping: "1 234" would mean 1.234 and 1234.
    for (decimal, grouping) in [(' ', '\u{a0}'), ('\u{202f}', ' '), ('\u{a0}', '\u{202f}')] {
        assert_eq!(
            NumberLocale::new(decimal, Some(grouping)),
            Err(NumberLocaleError::SameSeparators { decimal, grouping }),
            "{decimal:?} {grouping:?}"
        );
    }
    assert!(NumberLocale::new(',', Some('\u{a0}')).is_ok());
    assert_eq!(
        NumberLocale::new('5', None),
        Err(NumberLocaleError::InvalidSeparator('5'))
    );
    assert_eq!(
        NumberLocale::new('.', Some('-')),
        Err(NumberLocaleError::InvalidSeparator('-'))
    );
    assert_eq!(
        NumberLocale::new(' ', None),
        Err(NumberLocaleError::InvalidSeparator(' '))
    );
}
