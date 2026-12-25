//! Option pricing and multi-leg strategies: Black-Scholes-Merton with a dividend yield, Black-76 on a
//! forward (the same formula with spot = F and yield = rate), a bisection IV solver, and strategy payoff analysis.
//! Times are seconds since 1970.

use crate::ta::{max2, min2, max_of, min_of};

// On Apple platforms the system C library's erfc, so results match the recorded ones bit for bit.
// Elsewhere a portable one (musl's, via the libm crate), so Linux, Windows and Android agree with each other.
#[cfg(target_vendor = "apple")]
fn erfc(x: f64) -> f64 {
    extern "C" {
        fn erfc(x: f64) -> f64;
    }
    unsafe { erfc(x) }
}
#[cfg(not(target_vendor = "apple"))]
fn erfc(x: f64) -> f64 {
    libm::erfc(x)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OptionRight {
    Call,
    Put,
}

impl OptionRight {
    pub fn code(self) -> &'static str {
        if self == OptionRight::Call { "C" } else { "P" }
    }
    pub fn name(self) -> &'static str {
        if self == OptionRight::Call { "Call" } else { "Put" }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Greeks {
    pub delta: f64,
    pub gamma: f64,
    /// Per calendar day.
    pub theta: f64,
    /// Per volatility point (1%).
    pub vega: f64,
    /// Per 1% rate change.
    pub rho: f64,
}

impl std::ops::Add for Greeks {
    type Output = Greeks;
    fn add(self, b: Greeks) -> Greeks {
        Greeks {
            delta: self.delta + b.delta,
            gamma: self.gamma + b.gamma,
            theta: self.theta + b.theta,
            vega: self.vega + b.vega,
            rho: self.rho + b.rho,
        }
    }
}

impl std::ops::Mul<f64> for Greeks {
    type Output = Greeks;
    fn mul(self, k: f64) -> Greeks {
        Greeks { delta: self.delta * k, gamma: self.gamma * k, theta: self.theta * k, vega: self.vega * k, rho: self.rho * k }
    }
}

pub fn ncdf(x: f64) -> f64 {
    0.5 * erfc(-x / 2f64.sqrt())
}

pub fn npdf(x: f64) -> f64 {
    (-x * x / 2.0).exp() / (2.0 * std::f64::consts::PI).sqrt()
}

pub fn intrinsic(right: OptionRight, s: f64, k: f64) -> f64 {
    if right == OptionRight::Call { max2(s - k, 0.0) } else { max2(k - s, 0.0) }
}

pub fn price(right: OptionRight, s: f64, k: f64, t: f64, r: f64, q: f64, vol: f64) -> f64 {
    if !(t > 0.0 && vol > 0.0 && s > 0.0 && k > 0.0) {
        return intrinsic(right, s, k);
    }
    let sq = vol * t.sqrt();
    let d1 = ((s / k).ln() + (r - q + vol * vol / 2.0) * t) / sq;
    let d2 = d1 - sq;
    let (dq, dr) = ((-q * t).exp(), (-r * t).exp());
    if right == OptionRight::Call { s * dq * ncdf(d1) - k * dr * ncdf(d2) } else { k * dr * ncdf(-d2) - s * dq * ncdf(-d1) }
}

pub fn greeks(right: OptionRight, s: f64, k: f64, t: f64, r: f64, q: f64, vol: f64) -> Greeks {
    let call = right == OptionRight::Call;
    if !(t > 0.0 && vol > 0.0 && s > 0.0 && k > 0.0) {
        let itm = if call { s > k } else { s < k };
        return Greeks { delta: if itm { if call { 1.0 } else { -1.0 } } else { 0.0 }, ..Default::default() };
    }
    let sq = vol * t.sqrt();
    let d1 = ((s / k).ln() + (r - q + vol * vol / 2.0) * t) / sq;
    let d2 = d1 - sq;
    let (dq, dr) = ((-q * t).exp(), (-r * t).exp());
    let mut g = Greeks { gamma: dq * npdf(d1) / (s * sq), vega: s * dq * npdf(d1) * t.sqrt() / 100.0, ..Default::default() };
    if call {
        g.delta = dq * ncdf(d1);
        g.theta = (-s * dq * npdf(d1) * vol / (2.0 * t.sqrt()) - r * k * dr * ncdf(d2) + q * s * dq * ncdf(d1)) / 365.0;
        g.rho = k * t * dr * ncdf(d2) / 100.0;
    } else {
        g.delta = -dq * ncdf(-d1);
        g.theta = (-s * dq * npdf(d1) * vol / (2.0 * t.sqrt()) + r * k * dr * ncdf(-d2) - q * s * dq * ncdf(-d1)) / 365.0;
        g.rho = -k * t * dr * ncdf(-d2) / 100.0;
    }
    g
}

/// Volatility that gives `target` (None when the price is outside what any volatility gives).
pub fn implied_vol(right: OptionRight, target: f64, s: f64, k: f64, t: f64, r: f64, q: f64) -> Option<f64> {
    if !(t > 0.0 && target > 0.0 && s > 0.0 && k > 0.0) {
        return None;
    }
    let (mut lo, mut hi) = (0.001, 6.0);
    let (p_lo, p_hi) = (price(right, s, k, t, r, q, lo), price(right, s, k, t, r, q, hi));
    if !(target > p_lo - 1e-9 && target < p_hi) {
        return None;
    }
    for _ in 0..80 {
        let mid = (lo + hi) / 2.0;
        if price(right, s, k, t, r, q, mid) > target {
            hi = mid;
        } else {
            lo = mid;
        }
        if hi - lo < 1e-6 {
            break;
        }
    }
    Some((lo + hi) / 2.0)
}

/// Years from `now` to `expiry`.
pub fn years(expiry: f64, now: f64) -> f64 {
    max2(expiry - now, 0.0) / (365.0 * 86400.0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionModel {
    Bsm,
    Black76,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LegKind {
    Call,
    Put,
    Underlying,
}

impl LegKind {
    pub fn right(self) -> Option<OptionRight> {
        match self {
            LegKind::Call => Some(OptionRight::Call),
            LegKind::Put => Some(OptionRight::Put),
            LegKind::Underlying => None,
        }
    }
    pub fn code(self) -> &'static str {
        match self {
            LegKind::Call => "C",
            LegKind::Put => "P",
            LegKind::Underlying => "U",
        }
    }
    pub fn from_code(c: &str) -> Option<LegKind> {
        match c {
            "C" => Some(LegKind::Call),
            "P" => Some(LegKind::Put),
            "U" => Some(LegKind::Underlying),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            LegKind::Call => "Call",
            LegKind::Put => "Put",
            LegKind::Underlying => "Shares",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct OptionLeg {
    pub kind: LegKind,
    /// + long, − short (contracts; shares for the underlying).
    pub quantity: i64,
    /// The entry price for the underlying.
    pub strike: f64,
    pub expiry: f64,
    /// Paid (long) or received (short), per share / coin.
    pub price: f64,
    pub iv: f64,
}

/// The payoff chart's zoom: the price range shown, and the P&L range when the user scaled that axis (else it fits).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PayoffView {
    pub lo: f64,
    pub hi: f64,
    pub pnl_lo: Option<f64>,
    pub pnl_hi: Option<f64>,
}

impl PayoffView {
    /// At least 0.5% of spot wide, at most 20× spot, never below zero.
    pub fn clamped(lo: f64, hi: f64, spot: f64, pnl_lo: Option<f64>, pnl_hi: Option<f64>) -> PayoffView {
        let s = max2(spot, 0.01);
        let w = min2(max2(hi - lo, s * 0.005), s * 20.0);
        let mut l = (lo + hi) / 2.0 - w / 2.0;
        let mut h = l + w;
        if l < 0.0 {
            h -= l;
            l = 0.0;
        }
        let (mut pl, mut ph) = (pnl_lo, pnl_hi);
        if let (Some(a), Some(b)) = (pl, ph) {
            if b - a < 1.0 {
                let c = (a + b) / 2.0;
                pl = Some(c - 0.5);
                ph = Some(c + 0.5);
            }
        }
        PayoffView { lo: l, hi: h, pnl_lo: pl, pnl_hi: ph }
    }
}

/// The interest rate of made-up chains and of a strategy before it has its market's (chartizer-data `risk_free_rate`).
pub const DEFAULT_RATE: f64 = 0.04;

#[derive(Clone, Debug, PartialEq)]
pub struct OptionStrategy {
    pub name: String,
    pub symbol: String,
    pub legs: Vec<OptionLeg>,
    pub multiplier: f64,
    pub model: OptionModel,
    pub rate: f64,
    pub yield_: f64,
    pub view: Option<PayoffView>,
}

impl OptionStrategy {
    pub fn new(symbol: &str) -> Self {
        OptionStrategy {
            name: "Strategy".into(),
            symbol: symbol.into(),
            legs: vec![],
            multiplier: 100.0,
            model: OptionModel::Bsm,
            rate: DEFAULT_RATE,
            yield_: 0.0,
            view: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct StrategyAnalysis {
    /// > 0 debit, < 0 credit.
    pub cost: f64,
    /// None: unlimited.
    pub max_profit: Option<f64>,
    /// None: unlimited (a negative number otherwise).
    pub max_loss: Option<f64>,
    pub breakevens: Vec<f64>,
    pub prob_profit: Option<f64>,
    /// Position greeks (× multiplier and quantity).
    pub greeks: Greeks,
    /// First option expiry: "at expiry" is valued there.
    pub expiry: Option<f64>,
    pub prices: Vec<f64>,
    pub at_expiry: Vec<f64>,
    pub at_date: Vec<f64>,
}

impl OptionModel {
    /// As saved and as AI control names it.
    pub fn name(self) -> &'static str {
        if self == OptionModel::Black76 { "black76" } else { "bsm" }
    }

    /// By that name; Black-Scholes-Merton for any other.
    pub fn from_name(s: &str) -> OptionModel {
        if s == OptionModel::Black76.name() { OptionModel::Black76 } else { OptionModel::Bsm }
    }

    /// What holding the underlying costs or pays in the model: a future's price grows with nothing (the rate cancels).
    pub fn carry(self, rate: f64, yield_: f64) -> f64 {
        if self == OptionModel::Black76 { rate } else { yield_ }
    }
}

impl OptionStrategy {
    pub fn carry(&self) -> f64 {
        self.model.carry(self.rate, self.yield_)
    }

    pub fn first_expiry(&self) -> Option<f64> {
        let e: Vec<f64> = self.legs.iter().filter(|l| l.kind != LegKind::Underlying).map(|l| l.expiry).collect();
        if e.is_empty() { None } else { Some(min_of(&e)) }
    }

    /// Value of the position per unit at underlying `s` on `date` (legs past expiry at intrinsic value).
    pub fn value(&self, s: f64, date: f64, iv_shift: f64) -> f64 {
        self.legs.iter().fold(0.0, |sum, l| match l.kind.right() {
            None => sum + l.quantity as f64 * s / max2(self.multiplier, 1.0),
            Some(r) => {
                let t = years(l.expiry, date);
                let v = price(r, s, l.strike, t, self.rate, self.carry(), max2(l.iv * (1.0 + iv_shift), 0.001));
                sum + l.quantity as f64 * v
            }
        })
    }

    pub fn entry_cost(&self) -> f64 {
        self.legs.iter().fold(0.0, |a, l| {
            a + l.quantity as f64 * if l.kind == LegKind::Underlying { l.strike / max2(self.multiplier, 1.0) } else { l.price }
        })
    }

    pub fn pnl(&self, s: f64, date: f64, iv_shift: f64) -> f64 {
        (self.value(s, date, iv_shift) - self.entry_cost()) * self.multiplier
    }

    /// Position greeks on `date` at `spot`.
    pub fn greeks(&self, spot: f64, date: f64, iv_shift: f64) -> Greeks {
        self.legs.iter().fold(Greeks::default(), |sum, l| match l.kind.right() {
            None => sum + Greeks { delta: l.quantity as f64, ..Default::default() },
            Some(r) => {
                let g = greeks(r, spot, l.strike, years(l.expiry, date), self.rate, self.carry(), max2(l.iv * (1.0 + iv_shift), 0.001));
                sum + g * (l.quantity as f64 * self.multiplier)
            }
        })
    }

    /// P&L curves at the first expiry and on `date`, max profit / loss, breakevens and the chance of a profit at
    /// expiry (log-normal at the legs' average volatility).
    pub fn analyze(&self, spot: f64, date: f64, iv_shift: f64, range: Option<(f64, f64)>, points: usize) -> StrategyAnalysis {
        let exp = self.first_expiry().unwrap_or(date + 30.0 * 86400.0);
        let strikes: Vec<f64> = self.legs.iter().filter(|l| l.kind != LegKind::Underlying).map(|l| l.strike).collect();
        let lo0 = min2(if strikes.is_empty() { spot } else { min_of(&strikes) }, spot);
        let hi0 = max2(if strikes.is_empty() { spot } else { max_of(&strikes) }, spot);
        let pad = max2((hi0 - lo0) * 0.6, spot * 0.15);
        let (rl, ru) = range.unwrap_or((max2(lo0 - pad, 0.0), hi0 + pad));
        let mut xs: Vec<f64> = (0..points).map(|i| rl + (ru - rl) * i as f64 / (points - 1) as f64).collect();
        // The sample next to a strike is the strike: the curve has its corners there.
        for k in strikes.iter().filter(|k| **k > rl && **k < ru) {
            xs[((k - rl) / (ru - rl) * (points - 1) as f64).round() as usize] = *k;
        }
        let at_exp: Vec<f64> = xs.iter().map(|x| self.pnl(*x, exp, iv_shift)).collect();
        let now = min2(date, exp);
        let at_date: Vec<f64> = xs.iter().map(|x| self.pnl(*x, now, iv_shift)).collect();

        // Extremes over a wide range, the strikes among its prices: the curve has its corners there. A slope at the far
        // end means unlimited.
        let far = max2(hi0, spot) * 4.0;
        let mut wide: Vec<f64> = (0..=2000).map(|i| i as f64 / 2000.0 * far).chain(strikes).collect();
        wide.sort_by(f64::total_cmp);
        wide.dedup();
        let at = |x: f64| self.pnl(x, exp, iv_shift);
        let vals: Vec<f64> = wide.iter().map(|x| at(*x)).collect();
        let n = wide.len();
        let slope_hi = (vals[n - 1] - vals[n - 2]) / (wide[n - 1] - wide[n - 2]);
        let max_p = if slope_hi > 1e-6 { None } else { Some(max_of(&vals)) };
        let max_l = if slope_hi < -1e-6 { None } else { Some(min_of(&vals)) };

        // Breakevens: where the expiry curve crosses zero, each halved in on between two prices of the range.
        let mut be = vec![];
        for i in 1..n {
            let below = vals[i - 1] < 0.0;
            if below != (vals[i] < 0.0) {
                let (mut a, mut b) = (wide[i - 1], wide[i]);
                for _ in 0..60 {
                    let m = (a + b) / 2.0;
                    if (at(m) < 0.0) == below { a = m } else { b = m }
                }
                be.push(b);
            }
        }

        // Probability of profit: the log-normal chance, at expiry, of each stretch between breakevens that has one.
        let ivs: Vec<f64> = self.legs.iter().filter(|l| l.kind != LegKind::Underlying).map(|l| l.iv).collect();
        let t = years(exp, date);
        let mut pop = None;
        if !ivs.is_empty() && t > 0.0 && spot > 0.0 {
            let vol = max2(ivs.iter().fold(0.0, |a, b| a + b) / ivs.len() as f64 * (1.0 + iv_shift), 0.001);
            let (rate, q) = (self.rate, self.carry());
            let cdf = |x: f64| if x <= 0.0 { 0.0 } else { ncdf(((x / spot).ln() - (rate - q - vol * vol / 2.0) * t) / (vol * t.sqrt())) };
            let ends: Vec<f64> = [0.0].into_iter().chain(be.iter().copied()).chain([far]).collect();
            let p = ends.windows(2).filter(|e| at((e[0] + e[1]) / 2.0) > 0.0).fold(0.0, |p, e| {
                p + if e[1] == far { 1.0 } else { cdf(e[1]) } - cdf(e[0])
            });
            pop = Some(min2(max2(p, 0.0), 1.0));
        }
        StrategyAnalysis {
            cost: self.entry_cost() * self.multiplier,
            max_profit: max_p,
            max_loss: max_l,
            breakevens: be,
            prob_profit: pop,
            greeks: self.greeks(spot, now, iv_shift),
            expiry: self.first_expiry(),
            prices: xs,
            at_expiry: at_exp,
            at_date,
        }
    }
}
