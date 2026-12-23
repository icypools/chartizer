//! Spread and ratio symbols like "AAPL/COST", "(NVDA+AMD)/2" or "SPY*2-QQQ" (Expression.swift): + - * / parentheses,
//! numbers and any number of tickers.

use crate::model::Interval;
use crate::ta::{max2, min2};
use crate::Bar;
use chrono::{TimeZone, Utc};
use chrono_tz::Tz;
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Num(f64),
    Sym(String),
    Neg(Box<Expr>),
    Bin(char, Box<Expr>, Box<Expr>),
}

impl Expr {
    /// The tickers it reads, sorted, each once.
    pub fn symbols(&self) -> Vec<String> {
        let mut out = vec![];
        self.collect(&mut out);
        out.sort();
        out.dedup();
        out
    }

    fn collect(&self, out: &mut Vec<String>) {
        match self {
            Expr::Num(_) => {}
            Expr::Sym(s) => out.push(s.clone()),
            Expr::Neg(e) => e.collect(out),
            Expr::Bin(_, a, b) => {
                a.collect(out);
                b.collect(out);
            }
        }
    }

    /// The value, or None when a ticker has none or it divides by zero.
    pub fn eval(&self, value: &dyn Fn(&str) -> Option<f64>) -> Option<f64> {
        match self {
            Expr::Num(n) => Some(*n),
            Expr::Sym(s) => value(s),
            Expr::Neg(e) => e.eval(value).map(|x| -x),
            Expr::Bin(op, a, b) => {
                let (x, y) = (a.eval(value)?, b.eval(value)?);
                match op {
                    '+' => Some(x + y),
                    '-' => Some(x - y),
                    '*' => Some(x * y),
                    _ => if y == 0.0 { None } else { Some(x / y) },
                }
            }
        }
    }

    /// Parses a formula; None for a plain single ticker (normal symbols take the fast path) and for a bare number
    /// (a ticker being typed, such as "2330").
    pub fn parse(text: &str) -> Option<Expr> {
        let mut p = Parser { c: text.to_uppercase().chars().collect(), i: 0 };
        let e = p.expr()?;
        if !p.at_end() {
            return None;
        }
        if matches!(e, Expr::Sym(_)) || e.symbols().is_empty() {
            return None;
        }
        Some(e)
    }

    /// For tests and debugging: "(/ AAPL COST)".
    pub fn tree(&self, num: &dyn Fn(f64) -> String) -> String {
        match self {
            Expr::Num(n) => num(*n),
            Expr::Sym(s) => s.clone(),
            Expr::Neg(e) => format!("(- {})", e.tree(num)),
            Expr::Bin(c, a, b) => format!("({c} {} {})", a.tree(num), b.tree(num)),
        }
    }
}

struct Parser {
    c: Vec<char>,
    i: usize,
}

impl Parser {
    fn skip(&mut self) {
        while self.i < self.c.len() && self.c[self.i] == ' ' {
            self.i += 1;
        }
    }
    fn at_end(&mut self) -> bool {
        self.skip();
        self.i >= self.c.len()
    }
    fn peek(&mut self) -> Option<char> {
        self.skip();
        self.c.get(self.i).copied()
    }

    fn expr(&mut self) -> Option<Expr> {
        let mut lhs = self.term()?;
        while let Some(op @ ('+' | '-')) = self.peek() {
            self.i += 1;
            let rhs = self.term()?;
            lhs = Expr::Bin(op, Box::new(lhs), Box::new(rhs));
        }
        Some(lhs)
    }

    fn term(&mut self) -> Option<Expr> {
        let mut lhs = self.factor()?;
        while let Some(op @ ('*' | '/')) = self.peek() {
            self.i += 1;
            let rhs = self.factor()?;
            lhs = Expr::Bin(op, Box::new(lhs), Box::new(rhs));
        }
        Some(lhs)
    }

    fn factor(&mut self) -> Option<Expr> {
        let ch = self.peek()?;
        if ch == '-' {
            self.i += 1;
            return self.factor().map(|e| Expr::Neg(Box::new(e)));
        }
        if ch == '(' {
            self.i += 1;
            let e = self.expr();
            if self.peek() != Some(')') {
                return None;
            }
            self.i += 1;
            return e;
        }
        if ch.is_numeric() || ch == '.' {
            let mut s = String::new();
            while self.i < self.c.len() && (self.c[self.i].is_numeric() || self.c[self.i] == '.') {
                s.push(self.c[self.i]);
                self.i += 1;
            }
            return s.parse::<f64>().ok().map(Expr::Num);
        }
        // Ticker: letters, digits, '.', ':', '!', '^', '=', '_' and '-' when it joins two letters (BTC-USD, BRK-B).
        let mut s = String::new();
        while self.i < self.c.len() {
            let x = self.c[self.i];
            if x.is_alphabetic() || x.is_numeric() || ".:!^=_".contains(x) {
                s.push(x);
                self.i += 1;
                continue;
            }
            if x == '-'
                && s.chars().last().is_some_and(|l| l.is_alphabetic())
                && self.i + 1 < self.c.len()
                && self.c[self.i + 1].is_alphabetic()
            {
                s.push(x);
                self.i += 1;
                continue;
            }
            break;
        }
        if s.is_empty() { None } else { Some(Expr::Sym(s)) }
    }
}

/// Daily and longer bars from different markets carry different clock times; they are matched by date in `tz`.
pub fn bucket(t: f64, iv: Interval, tz: Tz) -> f64 {
    if iv.is_intraday() {
        return t;
    }
    let s = t + 6.0 * 3600.0;
    let d = Utc.timestamp_opt(s.floor() as i64, 0).unwrap().with_timezone(&tz).date_naive();
    crate::model::day_start(d, &tz) as f64
}

/// The formula's bars at each time every leaf has (`series`: each leaf's bars by bucketed time, as f64 bits).
pub fn combine(e: &Expr, series: &HashMap<String, HashMap<u64, Bar>>, times: &[f64]) -> Vec<Bar> {
    let mut ts = times.to_vec();
    ts.sort_by(|a, b| a.partial_cmp(b).unwrap());
    ts.into_iter()
        .filter_map(|t| {
            let val = |f: fn(&Bar) -> f64| e.eval(&|s: &str| series.get(s).and_then(|m| m.get(&t.to_bits())).map(f));
            let (o, h, l, c) = (val(|b| b.open)?, val(|b| b.high)?, val(|b| b.low)?, val(|b| b.close)?);
            Some(Bar {
                time: t,
                open: o,
                high: max2(max2(max2(o, h), l), c),
                low: min2(min2(min2(o, h), l), c),
                close: c,
                volume: 0.0,
            })
        })
        .collect()
}
