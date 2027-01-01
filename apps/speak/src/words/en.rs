//! English numbers, in words.

const SMALL: [&str; 20] = [
    "zero",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
];
const TENS: [&str; 8] = [
    "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
];
const LARGE: [(u64, &str); 4] = [
    (1_000_000_000_000, "trillion"),
    (1_000_000_000, "billion"),
    (1_000_000, "million"),
    (1_000, "thousand"),
];
pub const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

pub fn number(n: u64) -> String {
    let mut out: Vec<String> = vec![];
    let mut rest = n;
    for (size, name) in LARGE {
        if rest >= size {
            out.push(number(rest / size));
            out.push(name.into());
            rest %= size
        }
    }
    if rest >= 100 {
        out.push(SMALL[(rest / 100) as usize].into());
        out.push("hundred".into());
        rest %= 100
    }
    if rest >= 20 {
        out.push(TENS[(rest / 10 - 2) as usize].into());
        rest %= 10
    }
    if rest > 0 || n == 0 {
        out.push(SMALL[rest as usize].into())
    }
    out.join(" ")
}
/// Two and two: `twenty twenty seven`.
pub fn year(n: u64) -> String {
    match (n / 100, n % 100) {
        (_, _) if n % 1000 < 10 => number(n),
        (a, 0) => format!("{} hundred", number(a)),
        (a, b @ 1..10) => format!("{} oh {}", number(a), number(b)),
        (a, b) => format!("{} {}", number(a), number(b)),
    }
}
/// The first, the twenty second.
pub fn nth(n: u64) -> String {
    let all = number(n);
    let (before, last) = match all.rsplit_once(' ') {
        Some((b, l)) => (format!("{b} "), l),
        None => (String::new(), &*all),
    };
    let last = match last {
        "one" => "first".into(),
        "two" => "second".into(),
        "three" => "third".into(),
        "five" => "fifth".into(),
        "eight" => "eighth".into(),
        "nine" => "ninth".into(),
        "twelve" => "twelfth".into(),
        l => match l.strip_suffix('y') {
            Some(l) => format!("{l}ieth"),
            None => format!("{l}th"),
        },
    };
    before + &last
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbers_are_words() {
        assert_eq!(number(0), "zero");
        assert_eq!(number(42), "forty two");
        assert_eq!(number(515), "five hundred fifteen");
        assert_eq!(number(1_200_003), "one million two hundred thousand three");
        assert_eq!(year(2027), "twenty twenty seven");
        assert_eq!(year(2005), "two thousand five");
        assert_eq!(year(1905), "nineteen oh five");
        assert_eq!(nth(31), "thirty first");
        assert_eq!(nth(20), "twentieth");
        assert_eq!(nth(12), "twelfth");
    }
}
