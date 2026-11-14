use super::Lang;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluralCategory {
    Zero,
    One,
    Two,
    Few,
    Many,
    Other,
}

impl PluralCategory {
    pub fn suffix(self) -> &'static str {
        match self {
            PluralCategory::Zero => "zero",
            PluralCategory::One => "one",
            PluralCategory::Two => "two",
            PluralCategory::Few => "few",
            PluralCategory::Many => "many",
            PluralCategory::Other => "other",
        }
    }
}

pub fn plural_category(lang: Lang, n: i64) -> PluralCategory {
    let n = n.unsigned_abs();
    let (m10, m100) = (n % 10, n % 100);
    use PluralCategory::*;
    match lang {
        Lang::Japanese | Lang::Korean | Lang::Chinese | Lang::Indonesian | Lang::Vietnamese => Other,
        Lang::Arabic => match n {
            0 => Zero,
            1 => One,
            2 => Two,
            _ if (3..=10).contains(&m100) => Few,
            _ if (11..=99).contains(&m100) => Many,
            _ => Other,
        },
        Lang::Hebrew => match n {
            1 => One,
            2 => Two,
            _ => Other,
        },
        Lang::French | Lang::Portuguese => {
            if n == 0 || n == 1 {
                One
            } else {
                Other
            }
        }
        Lang::Russian | Lang::Ukrainian | Lang::Serbian => {
            if m10 == 1 && m100 != 11 {
                One
            } else if (2..=4).contains(&m10) && !(12..=14).contains(&m100) {
                Few
            } else {
                Many
            }
        }
        Lang::Polish => {
            if n == 1 {
                One
            } else if (2..=4).contains(&m10) && !(12..=14).contains(&m100) {
                Few
            } else {
                Many
            }
        }
        Lang::Latvian => {
            if m10 == 0 || (11..=19).contains(&m100) {
                Zero
            } else if m10 == 1 {
                One
            } else {
                Other
            }
        }
        Lang::Czech => {
            if n == 1 {
                One
            } else if (2..=4).contains(&n) {
                Few
            } else {
                Other
            }
        }
        _ => {
            if n == 1 {
                One
            } else {
                Other
            }
        }
    }
}
