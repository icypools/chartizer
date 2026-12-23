//! Technical-analysis primitives. NaN marks "no value"; the averages restart after a gap.

use crate::Bar;

const NAN: f64 = f64::NAN;

/// Simple moving average; a NaN input resets the window.
pub fn sma(x: &[f64], n: usize) -> Vec<f64> {
    let mut out = vec![NAN; x.len()];
    let mut sum = 0.0;
    let mut window: std::collections::VecDeque<f64> = std::collections::VecDeque::with_capacity(n + 1);
    for (i, &v) in x.iter().enumerate() {
        if v.is_nan() {
            sum = 0.0;
            window.clear();
            continue;
        }
        window.push_back(v);
        sum += v;
        if window.len() > n {
            sum -= window.pop_front().unwrap();
        }
        if window.len() == n {
            out[i] = sum / n as f64;
        }
    }
    out
}

pub fn ema(x: &[f64], n: usize) -> Vec<f64> {
    smooth(x, 2.0 / (n as f64 + 1.0), n)
}

/// Wilder's smoothing (RMA), used by RSI, ATR and ADX.
pub fn rma(x: &[f64], n: usize) -> Vec<f64> {
    smooth(x, 1.0 / n as f64, n)
}

/// Exponential smoothing seeded with the mean of the first `n` values; NaN inputs are skipped (not reset).
fn smooth(x: &[f64], alpha: f64, n: usize) -> Vec<f64> {
    let mut out = vec![NAN; x.len()];
    let (mut prev, mut seed_sum, mut seed_cnt) = (NAN, 0.0, 0usize);
    for (i, &v) in x.iter().enumerate() {
        if v.is_nan() {
            continue;
        }
        if prev.is_nan() {
            seed_sum += v;
            seed_cnt += 1;
            if seed_cnt == n {
                prev = seed_sum / n as f64;
                out[i] = prev;
            }
        } else {
            prev = alpha * v + (1.0 - alpha) * prev;
            out[i] = prev;
        }
    }
    out
}

/// Linearly weighted moving average; any NaN in the window gives NaN.
pub fn wma(x: &[f64], n: usize) -> Vec<f64> {
    let mut out = vec![NAN; x.len()];
    if n == 0 || x.len() < n {
        return out;
    }
    let denom = (n * (n + 1) / 2) as f64;
    for i in (n - 1)..x.len() {
        let mut s = 0.0;
        let mut bad = false;
        for k in 0..n {
            let v = x[i + 1 + k - n];
            if v.is_nan() {
                bad = true;
                break;
            }
            s += v * (k + 1) as f64;
        }
        if !bad {
            out[i] = s / denom;
        }
    }
    out
}

/// Population standard deviation over the window.
pub fn stdev(x: &[f64], n: usize) -> Vec<f64> {
    let mut out = vec![NAN; x.len()];
    if n <= 1 || x.len() < n {
        return out;
    }
    for i in (n - 1)..x.len() {
        let w = &x[i + 1 - n..=i];
        if w.iter().any(|v| v.is_nan()) {
            continue;
        }
        let m = w.iter().fold(0.0, |a, v| a + v) / n as f64;
        out[i] = (w.iter().fold(0.0, |a, v| a + (v - m) * (v - m)) / n as f64).sqrt();
    }
    out
}

/// Swift's two-argument `max(x, y)`: `y >= x ? y : x` (ties and signed zeros resolve the same way).
pub fn max2(x: f64, y: f64) -> f64 {
    if y >= x { y } else { x }
}

/// Swift's two-argument `min(x, y)`: `y < x ? y : x`.
pub fn min2(x: f64, y: f64) -> f64 {
    if y < x { y } else { x }
}

/// Swift's `Sequence.max()`: keeps the first element unless a later one compares greater (so NaN behaves the same).
pub fn max_of(w: &[f64]) -> f64 {
    let mut r = w[0];
    for &e in &w[1..] {
        if r < e {
            r = e;
        }
    }
    r
}

pub fn min_of(w: &[f64]) -> f64 {
    let mut r = w[0];
    for &e in &w[1..] {
        if e < r {
            r = e;
        }
    }
    r
}

fn rolling(x: &[f64], n: usize, f: fn(&[f64]) -> f64) -> Vec<f64> {
    let mut out = vec![NAN; x.len()];
    if n == 0 || x.len() < n {
        return out;
    }
    for i in (n - 1)..x.len() {
        out[i] = f(&x[i + 1 - n..=i]);
    }
    out
}

pub fn highest(x: &[f64], n: usize) -> Vec<f64> {
    rolling(x, n, max_of)
}

pub fn lowest(x: &[f64], n: usize) -> Vec<f64> {
    rolling(x, n, min_of)
}

pub fn true_range(b: &[Bar]) -> Vec<f64> {
    (0..b.len())
        .map(|i| {
            if i == 0 {
                b[i].high - b[i].low
            } else {
                let a = b[i].high - b[i].low;
                let c = (b[i].high - b[i - 1].close).abs();
                let d = (b[i].low - b[i - 1].close).abs();
                max2(max2(a, c), d)
            }
        })
        .collect()
}

pub fn atr(b: &[Bar], n: usize) -> Vec<f64> {
    rma(&true_range(b), n)
}

pub fn rsi(x: &[f64], n: usize) -> Vec<f64> {
    let mut up = vec![NAN; x.len()];
    let mut dn = vec![NAN; x.len()];
    for i in 1..x.len().max(1) {
        let d = x[i] - x[i - 1];
        up[i] = max2(d, 0.0);
        dn[i] = max2(-d, 0.0);
    }
    let (au, ad) = (rma(&up, n), rma(&dn, n));
    (0..x.len())
        .map(|i| {
            if au[i].is_nan() || ad[i].is_nan() {
                NAN
            } else if ad[i] == 0.0 {
                100.0
            } else if au[i] == 0.0 {
                0.0
            } else {
                100.0 - 100.0 / (1.0 + au[i] / ad[i])
            }
        })
        .collect()
}

pub fn zip2(a: &[f64], b: &[f64], f: impl Fn(f64, f64) -> f64) -> Vec<f64> {
    (0..a.len()).map(|i| if a[i].is_nan() || b[i].is_nan() { NAN } else { f(a[i], b[i]) }).collect()
}

pub fn change(x: &[f64], n: usize) -> Vec<f64> {
    (0..x.len())
        .map(|i| if i >= n && !x[i].is_nan() && !x[i - n].is_nan() { x[i] - x[i - n] } else { NAN })
        .collect()
}
