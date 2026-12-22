use super::contiguous_run;

fn naive(needle: &[char], hay: &[(char, bool)]) -> Option<usize> {
    hay.windows(needle.len())
        .position(|window| window.iter().map(|(c, _)| *c).eq(needle.iter().copied()))
}

/// Every word of `length` over a repetitive alphabet.
fn words(length: usize) -> Vec<Vec<char>> {
    const ALPHABET: [char; 3] = ['a', 'b', 'c'];
    (0..ALPHABET.len().pow(length as u32))
        .map(|mut n| {
            (0..length)
                .map(|_| {
                    let c = ALPHABET[n % ALPHABET.len()];
                    n /= ALPHABET.len();
                    c
                })
                .collect()
        })
        .collect()
}

#[test]
fn the_linear_run_search_agrees_with_a_window_scan() {
    // Small needles and texts where the failure table's fallbacks matter.
    for needle_length in 1..=4 {
        for needle in words(needle_length) {
            for hay_length in 0..=6 {
                for text in words(hay_length) {
                    let hay: Vec<(char, bool)> = text.iter().map(|c| (*c, false)).collect();
                    assert_eq!(
                        contiguous_run(&needle, &hay),
                        naive(&needle, &hay),
                        "{needle:?} in {text:?}"
                    );
                }
            }
        }
    }
    // The review's adversarial case: a run of `a`s followed by `b`.
    let needle: Vec<char> = "a".repeat(2000).chars().chain(['b']).collect();
    let hay: Vec<(char, bool)> = "a"
        .repeat(4000)
        .chars()
        .chain("b".repeat(10).chars())
        .map(|c| (c, false))
        .collect();
    assert_eq!(contiguous_run(&needle, &hay), Some(2000));
}
