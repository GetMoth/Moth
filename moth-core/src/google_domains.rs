//! Google's published country domains (`https://www.google.com/supported_domains`), as the part
//! after `google.`. See src-tauri/README.md "Store login window" for how to extend the list.

const COUNTRY_TLDS: &[&str] = &[
    "ad", "ae", "al", "am", "as", "at", "az", "ba", "be", "bf", "bg", "bi", "bj", "bs", "bt", "by", "ca", "cd", "cf", "cg", "ch", "ci", "cl", "cm", "cn", "co.ao", "co.bw", "co.ck", "co.cr", "co.id",
    "co.il", "co.in", "co.jp", "co.ke", "co.kr", "co.ls", "co.ma", "co.mz", "co.nz", "co.th", "co.tz", "co.ug", "co.uk", "co.uz", "co.ve", "co.vi", "co.za", "co.zm", "co.zw", "com.af", "com.ag",
    "com.ai", "com.ar", "com.au", "com.bd", "com.bh", "com.bn", "com.bo", "com.br", "com.bz", "com.co", "com.cu", "com.cy", "com.do", "com.ec", "com.eg", "com.et", "com.fj", "com.gh", "com.gi",
    "com.gt", "com.hk", "com.jm", "com.kh", "com.kw", "com.lb", "com.ly", "com.mm", "com.mt", "com.mx", "com.my", "com.na", "com.ng", "com.ni", "com.np", "com.om", "com.pa", "com.pe", "com.pg",
    "com.ph", "com.pk", "com.pr", "com.py", "com.qa", "com.sa", "com.sb", "com.sg", "com.sl", "com.sv", "com.tj", "com.tr", "com.tw", "com.ua", "com.uy", "com.vc", "com.vn", "cv", "cz", "de", "dj",
    "dk", "dm", "dz", "ee", "es", "fi", "fm", "fr", "ga", "ge", "gg", "gl", "gm", "gr", "gy", "hn", "hr", "ht", "hu", "ie", "im", "iq", "is", "it", "je", "jo", "kg", "ki", "kz", "la", "li", "lk",
    "lt", "lu", "lv", "md", "me", "mg", "mk", "ml", "mn", "ms", "mu", "mv", "mw", "ne", "nl", "no", "nr", "nu", "pl", "pn", "ps", "pt", "ro", "rs", "ru", "rw", "sc", "se", "sh", "si", "sk", "sm",
    "sn", "so", "sr", "st", "td", "tg", "tk", "tl", "tm", "tn", "to", "tt", "vg", "vu", "ws",
];

/// The sign-in hosts Google serves on each country domain.
const SIGN_IN_LABELS: [&str; 2] = ["accounts", "consent"];

/// Whether `host` is exactly `accounts.google.<tld>` or `consent.google.<tld>` for a listed
/// country `<tld>`. Whole-host match: no further labels, no trailing dot, no other subdomain.
pub fn is_google_country_sign_in_host(host: &str) -> bool {
    let Some((label, rest)) = host.split_once('.') else { return false };
    SIGN_IN_LABELS.contains(&label) && rest.strip_prefix("google.").is_some_and(|tld| COUNTRY_TLDS.binary_search(&tld).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_sorted_and_has_no_duplicates() {
        assert!(COUNTRY_TLDS.windows(2).all(|w| w[0] < w[1]), "unsorted or duplicate entry");
        assert_eq!(COUNTRY_TLDS.len(), 189);
    }

    #[test]
    fn sign_in_hosts_on_listed_country_domains_match() {
        for ok in ["accounts.google.rs", "consent.google.rs", "accounts.google.de", "accounts.google.co.uk", "consent.google.com.br", "accounts.google.co.jp", "accounts.google.ws"] {
            assert!(is_google_country_sign_in_host(ok), "{ok}");
        }
    }

    #[test]
    fn look_alikes_and_other_hosts_do_not() {
        for bad in [
            "accounts.google.rs.evil.com",
            "accounts.google.xx",
            "accounts.google.com",
            "evilaccounts.google.rs",
            "evil.accounts.google.rs",
            "www.google.rs",
            "google.rs",
            "mail.google.rs",
            "sites.google.rs",
            "accounts.google.rs.",
            "accounts.google.",
            "accounts.google",
            "accounts.googlers",
            "accounts.evilgoogle.rs",
            "accounts.google.co",
            "accounts.google.uk",
            "accounts.google.co.xx",
            "accounts.google.rs:8443",
            "user@accounts.google.rs",
            "ACCOUNTS.GOOGLE.RS",
            "",
            ".",
        ] {
            assert!(!is_google_country_sign_in_host(bad), "{bad}");
        }
    }
}
