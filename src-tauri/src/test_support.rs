pub fn body_of<'a>(src: &'a str, head: &str) -> &'a str {
    let start = src.find(head).unwrap_or_else(|| panic!("{head} not found"));
    &src[start..start + src[start..].find("\n}").unwrap()]
}
