//! Russian numbers. They change with what stands beside them, and a voice that reads figures guesses that wrongly.

/// How a number is used: `пять`, `пяти`, `пятью`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Case {
    Plain,
    Of,
    By,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    He,
    She,
    It,
}
use {Case::*, Kind::*};

#[rustfmt::skip]
const SMALL: [[&str; 3]; 20] = [
    ["ноль", "нуля", "нулём"], ["один", "одного", "одним"], ["два", "двух", "двумя"], ["три", "трёх", "тремя"],
    ["четыре", "четырёх", "четырьмя"], ["пять", "пяти", "пятью"], ["шесть", "шести", "шестью"],
    ["семь", "семи", "семью"], ["восемь", "восьми", "восемью"], ["девять", "девяти", "девятью"],
    ["десять", "десяти", "десятью"], ["одиннадцать", "одиннадцати", "одиннадцатью"],
    ["двенадцать", "двенадцати", "двенадцатью"], ["тринадцать", "тринадцати", "тринадцатью"],
    ["четырнадцать", "четырнадцати", "четырнадцатью"], ["пятнадцать", "пятнадцати", "пятнадцатью"],
    ["шестнадцать", "шестнадцати", "шестнадцатью"], ["семнадцать", "семнадцати", "семнадцатью"],
    ["восемнадцать", "восемнадцати", "восемнадцатью"], ["девятнадцать", "девятнадцати", "девятнадцатью"],
];
#[rustfmt::skip]
const TENS: [[&str; 3]; 8] = [
    ["двадцать", "двадцати", "двадцатью"], ["тридцать", "тридцати", "тридцатью"], ["сорок", "сорока", "сорока"],
    ["пятьдесят", "пятидесяти", "пятьюдесятью"], ["шестьдесят", "шестидесяти", "шестьюдесятью"],
    ["семьдесят", "семидесяти", "семьюдесятью"], ["восемьдесят", "восьмидесяти", "восемьюдесятью"],
    ["девяносто", "девяноста", "девяноста"],
];
#[rustfmt::skip]
const HUNDREDS: [[&str; 3]; 9] = [
    ["сто", "ста", "ста"], ["двести", "двухсот", "двумястами"], ["триста", "трёхсот", "тремястами"],
    ["четыреста", "четырёхсот", "четырьмястами"], ["пятьсот", "пятисот", "пятьюстами"],
    ["шестьсот", "шестисот", "шестьюстами"], ["семьсот", "семисот", "семьюстами"],
    ["восемьсот", "восьмисот", "восемьюстами"], ["девятьсот", "девятисот", "девятьюстами"],
];
#[rustfmt::skip]
const LARGE: [(u64, Kind, [&str; 3], [&str; 3]); 4] = [
    (1_000_000_000_000, He, ["триллион", "триллиона", "триллионов"], ["триллионом", "триллионами", "триллионами"]),
    (1_000_000_000, He, ["миллиард", "миллиарда", "миллиардов"], ["миллиардом", "миллиардами", "миллиардами"]),
    (1_000_000, He, ["миллион", "миллиона", "миллионов"], ["миллионом", "миллионами", "миллионами"]),
    (1_000, She, ["тысяча", "тысячи", "тысяч"], ["тысячей", "тысячами", "тысячами"]),
];
/// What is the first, the second: without its end, and the end when it is the plain one for a day or a year.
#[rustfmt::skip]
const NTH: [(&str, &str); 20] = [
    ("нулев", "ой"), ("перв", "ый"), ("втор", "ой"), ("трет", "ий"), ("четвёрт", "ый"), ("пят", "ый"),
    ("шест", "ой"), ("седьм", "ой"), ("восьм", "ой"), ("девят", "ый"), ("десят", "ый"), ("одиннадцат", "ый"),
    ("двенадцат", "ый"), ("тринадцат", "ый"), ("четырнадцат", "ый"), ("пятнадцат", "ый"), ("шестнадцат", "ый"),
    ("семнадцат", "ый"), ("восемнадцат", "ый"), ("девятнадцат", "ый"),
];
#[rustfmt::skip]
const NTH_TENS: [(&str, &str); 8] = [
    ("двадцат", "ый"), ("тридцат", "ый"), ("сороков", "ой"), ("пятидесят", "ый"), ("шестидесят", "ый"),
    ("семидесят", "ый"), ("восьмидесят", "ый"), ("девяност", "ый"),
];

/// Which of `файл`, `файла`, `файлов` goes with it.
pub fn one_few_many(n: u64, [one, few, many]: [&str; 3]) -> &str {
    match (n % 100, n % 10) {
        (11..=14, _) => many,
        (_, 1) => one,
        (_, 2..=4) => few,
        _ => many,
    }
}
pub fn number(n: u64, case: Case, kind: Kind) -> String {
    let mut out: Vec<&str> = vec![];
    let mut rest = n;
    let mut text = String::new();
    for (size, its, plain, by) in LARGE {
        let many = rest / size;
        rest %= size;
        if many == 0 {
            continue;
        }
        // a thousand by itself is not one thousand
        if many > 1 {
            text += &(number(many, case, its) + " ")
        }
        text += match case {
            Plain => one_few_many(many, plain),
            Of if many % 10 == 1 && many % 100 != 11 => plain[1],
            Of => plain[2],
            By => one_few_many(many, by),
        };
        text.push(' ')
    }
    let i = case as usize;
    if rest >= 100 {
        out.push(HUNDREDS[(rest / 100 - 1) as usize][i]);
        rest %= 100
    }
    if rest >= 20 {
        out.push(TENS[(rest / 10 - 2) as usize][i]);
        rest %= 10
    }
    if rest > 0 || n == 0 {
        out.push(match (rest, kind, case) {
            (1, She, Plain) => "одна",
            (1, She, _) => "одной",
            (1, It, Plain) => "одно",
            (2, She, Plain) => "две",
            (r, ..) => SMALL[r as usize][i],
        })
    }
    text += &out.join(" ");
    text.trim_end().into()
}
/// The `n`-th, with this end: `ый`, `ого`, `ом`, `ая`, `ое`, `ых`.
pub fn nth(n: u64, end: &str) -> String {
    let ended = |(stem, plain): (&str, &str)| match (stem, end) {
        ("трет", "ый") => "третий".into(),
        // the one that is soft inside
        ("трет", e) => {
            let soft = match e {
                "ого" => "его",
                "ом" => "ем",
                "ому" => "ему",
                "ая" => "я",
                "ое" => "е",
                "ых" => "их",
                e => e,
            };
            format!("треть{soft}")
        }
        (_, "ый") => format!("{stem}{plain}"),
        (_, e) => format!("{stem}{e}"),
    };
    let before = |n: u64| match n {
        0 => String::new(),
        n => number(n, Plain, He) + " ",
    };
    let (last, tens) = (n % 100, n % 100 / 10);
    match last {
        0 if n % 1000 == 0 && n > 0 => {
            let many = n / 1000;
            let how = if many > 1 {
                number(many, Of, He).replace(' ', "")
            } else {
                String::new()
            };
            ended((&format!("{how}тысячн"), "ый"))
        }
        0 if n > 0 => {
            let h = n % 1000 / 100;
            let how = if h > 1 { SMALL[h as usize][1] } else { "" };
            before(n / 1000 * 1000) + &ended((&format!("{how}сот"), "ый"))
        }
        0..20 => before(n - last) + &ended(NTH[last as usize]),
        _ if last % 10 == 0 => before(n - last) + &ended(NTH_TENS[tens as usize - 2]),
        _ => before(n - last % 10) + &ended(NTH[(last % 10) as usize]),
    }
}
/// `одна целая и пять десятых`; what is counted stands in the same form after all of them.
pub fn part(whole: u64, digits: &str) -> String {
    let n: u64 = digits.parse().unwrap_or_default();
    let of = match digits.len() {
        1 => ["десятая", "десятых"],
        2 => ["сотая", "сотых"],
        _ => ["тысячная", "тысячных"],
    };
    let one = |n: u64| n % 10 == 1 && n % 100 != 11;
    format!(
        "{} {} {} {}",
        number(whole, Plain, She),
        if one(whole) {
            "целая"
        } else {
            "целых"
        },
        number(n, Plain, She),
        of[usize::from(!one(n))]
    )
}
/// What the next word is, by how it ends. That is enough after one and two, and nothing else asks.
pub fn kind(n: u64, next: &str) -> Kind {
    let last = next
        .trim_end_matches(|c: char| !c.is_alphabetic())
        .to_lowercase();
    let ends = |with: &[&str]| with.iter().any(|e| last.ends_with(e));
    match n % 10 {
        1 if ends(&["а", "я", "ой", "ей"]) && !ends(&["дня"]) => She,
        1 if ends(&["о", "е"]) => It,
        1 if ends(&["ы", "и"]) => She,
        2 if ends(&["ы", "и", "ые", "ие"]) => She,
        _ => He,
    }
}
const OF: [&str; 14] = [
    "из",
    "до",
    "от",
    "без",
    "для",
    "около",
    "более",
    "менее",
    "больше",
    "меньше",
    "после",
    "свыше",
    "порядка",
    "кроме",
];
/// How the number is used, by the words beside it.
pub fn case(before: &str, next: &str) -> Case {
    let bare = |w: &str| w.trim_matches(|c: char| !c.is_alphabetic()).to_lowercase();
    let (before, next) = (bare(before), bare(next));
    if next.ends_with("ах") || next.ends_with("ях") || OF.contains(&&*before) {
        Of
    } else if next.ends_with("ами") || next.ends_with("ями") {
        By
    } else {
        Plain
    }
}
pub const MONTHS: [&str; 12] = [
    "января",
    "февраля",
    "марта",
    "апреля",
    "мая",
    "июня",
    "июля",
    "августа",
    "сентября",
    "октября",
    "ноября",
    "декабря",
];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbers_are_said_as_they_are_used() {
        let plain = |n| number(n, Plain, He);
        assert_eq!(plain(0), "ноль");
        assert_eq!(plain(21), "двадцать один");
        assert_eq!(number(21, Plain, She), "двадцать одна");
        assert_eq!(plain(515), "пятьсот пятнадцать");
        assert_eq!(plain(1000), "тысяча");
        assert_eq!(plain(2002), "две тысячи два");
        assert_eq!(plain(11_000), "одиннадцать тысяч");
        assert_eq!(
            plain(1_234_567),
            "миллион двести тридцать четыре тысячи пятьсот шестьдесят семь"
        );
        assert_eq!(number(3, Of, He), "трёх");
        assert_eq!(number(1000, Of, He), "тысячи");
        assert_eq!(number(5256, Of, He), "пяти тысяч двухсот пятидесяти шести");
        assert_eq!(number(42, By, He), "сорока двумя");
    }
    #[test]
    fn days_and_years_have_their_ends() {
        assert_eq!(nth(31, "ого"), "тридцать первого");
        assert_eq!(nth(3, "ого"), "третьего");
        assert_eq!(nth(3, "ый"), "третий");
        assert_eq!(nth(2, "ый"), "второй");
        assert_eq!(nth(2027, "ом"), "две тысячи двадцать седьмом");
        assert_eq!(nth(2000, "ый"), "двухтысячный");
        assert_eq!(nth(1900, "ый"), "тысяча девятисотый");
        assert_eq!(nth(1940, "ый"), "тысяча девятьсот сороковой");
        assert_eq!(nth(100, "ая"), "сотая");
    }
    #[test]
    fn parts_are_said() {
        assert_eq!(part(1, "5"), "одна целая пять десятых");
        assert_eq!(part(0, "25"), "ноль целых двадцать пять сотых");
        assert_eq!(part(21, "01"), "двадцать одна целая одна сотая");
    }
    #[test]
    fn what_stands_beside_it_decides() {
        assert_eq!(kind(1, "ошибка"), She);
        assert_eq!(kind(2, "строки,"), She);
        assert_eq!(kind(2, "новых файла"), He);
        assert_eq!(kind(1, "предупреждение"), It);
        assert_eq!(kind(1, "файл"), He);
        assert_eq!(case("в", "файлах"), Of);
        assert_eq!(case("до", "строк"), Of);
        assert_eq!(case("с", "файлами."), By);
        assert_eq!(case("нашлось", "ошибок"), Plain);
    }
}
