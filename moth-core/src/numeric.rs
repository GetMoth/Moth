pub fn round(value: f64, ndigits: i32) -> f64 {
    if !value.is_finite() {
        return value;
    }
    let digits = ndigits.max(0) as usize;
    format!("{value:.digits$}").parse::<f64>().unwrap()
}

pub fn median(values: &[f64]) -> f64 {
    let mut sorted: Vec<f64> = values.iter().copied().filter(|v| v.is_finite()).collect();
    sorted.sort_by(f64::total_cmp);
    let n = sorted.len();
    if n == 0 {
        return 0.0;
    }
    if n % 2 == 1 {
        sorted[n / 2]
    } else {
        (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0
    }
}

#[cfg(test)]
mod tests {
    use super::median;

    #[test]
    fn median_of_nothing_or_only_non_finite_values_is_zero_and_never_panics() {
        assert_eq!(median(&[]), 0.0);
        assert_eq!(median(&[f64::NAN, f64::INFINITY]), 0.0);
    }

    #[test]
    fn median_skips_non_finite_values() {
        assert_eq!(median(&[3.0, f64::NAN, 1.0, 2.0]), 2.0);
        assert_eq!(median(&[4.0, 1.0]), 2.5);
    }
}
