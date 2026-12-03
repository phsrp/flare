//! Calculator in root search: math, percentages, units, temperatures and currencies.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, channel};

#[derive(Default, Serialize, Deserialize, Clone)]
pub struct RateFile {
    pub time: i64,
    #[serde(default)]
    pub rates: HashMap<String, f64>,
}

#[derive(Default)]
pub struct Rates {
    pub data: RateFile,
    rx: Option<Receiver<RateFile>>,
}

pub fn init(app: &mut Flare) {
    app.st.rates.data = crate::store::load("currency");
    if crate::store::now_ms() - app.st.rates.data.time > 12 * 3_600_000 {
        let (tx, rx) = channel();
        app.st.rates.rx = Some(rx);
        std::thread::spawn(move || {
            let r: Result<serde_json::Value, _> = ureq::get("https://open.er-api.com/v6/latest/USD").call().and_then(|mut r| r.body_mut().read_json());
            if let Ok(v) = r {
                if let Some(obj) = v["rates"].as_object() {
                    let rates = obj.iter().filter_map(|(k, v)| v.as_f64().map(|f| (k.clone(), f))).collect();
                    let _ = tx.send(RateFile { time: crate::store::now_ms(), rates });
                }
            }
        });
    }
}

pub fn tick(app: &mut Flare) {
    if let Some(rx) = &app.st.rates.rx {
        if let Ok(d) = rx.try_recv() {
            crate::store::save("currency", &d);
            app.st.rates.data = d;
            app.st.rates.rx = None;
        }
    }
}

pub struct Answer {
    pub question: String,
    pub answer: String,
    pub integer: Option<i64>,
}

// ------------------------------------------------------------------ units
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Length,
    Mass,
    Time,
    Temp,
    Volume,
    Data,
    Angle,
    Area,
    Speed,
    Money,
}

#[derive(Clone, Debug)]
struct Unit {
    kind: Kind,
    factor: f64, // to base unit
    offset: f64, // temperatures: base = value * factor + offset (base is kelvin)
    name: String,
}

fn unit(name: &str, rates: &HashMap<String, f64>) -> Option<Unit> {
    use Kind::*;
    let u = |kind, factor: f64, disp: &str| Some(Unit { kind, factor, offset: 0.0, name: disp.into() });
    let lower = name.to_lowercase();
    // Currencies: 3-letter codes (any case) and a few names.
    let code = match lower.as_str() {
        "dollar" | "dollars" | "usd" | "$" => Some("USD"),
        "euro" | "euros" | "€" => Some("EUR"),
        "pound" | "pounds" | "gbp" | "£" => Some("GBP"),
        "yen" | "¥" => Some("JPY"),
        "rupee" | "rupees" => Some("INR"),
        _ => None,
    };
    let upper = name.to_uppercase();
    let code = code.map(|s| s.to_string()).or_else(|| (name.len() == 3 && name.chars().all(|c| c.is_ascii_alphabetic()) && rates.contains_key(&upper) && (name == upper || name == lower)).then(|| upper.clone()));
    if let Some(code) = code {
        if let Some(r) = rates.get(&code).filter(|r| **r > 0.0) {
            return u(Money, 1.0 / r, &code);
        }
        if code == "USD" {
            return u(Money, 1.0, "USD");
        }
    }
    match name {
        "m" | "meter" | "meters" | "metre" | "metres" => u(Length, 1.0, "m"),
        "km" | "kilometer" | "kilometers" | "kilometre" | "kilometres" => u(Length, 1000.0, "km"),
        "cm" | "centimeter" | "centimeters" => u(Length, 0.01, "cm"),
        "mm" | "millimeter" | "millimeters" => u(Length, 0.001, "mm"),
        "um" | "µm" | "micrometer" => u(Length, 1e-6, "µm"),
        "nm" | "nanometer" => u(Length, 1e-9, "nm"),
        "mi" | "mile" | "miles" => u(Length, 1609.344, "mi"),
        "yd" | "yard" | "yards" => u(Length, 0.9144, "yd"),
        "ft" | "foot" | "feet" => u(Length, 0.3048, "ft"),
        "in" | "inch" | "inches" => u(Length, 0.0254, "in"),
        "nmi" => u(Length, 1852.0, "nmi"),
        "kg" | "kilogram" | "kilograms" | "kilo" | "kilos" => u(Mass, 1.0, "kg"),
        "g" | "gram" | "grams" => u(Mass, 0.001, "g"),
        "mg" | "milligram" | "milligrams" => u(Mass, 1e-6, "mg"),
        "lb" | "lbs" | "lbm" => u(Mass, 0.45359237, "lb"),
        "oz" | "ounce" | "ounces" => u(Mass, 0.028349523125, "oz"),
        "st" | "stone" | "stones" => u(Mass, 6.35029318, "st"),
        "t" | "tonne" | "tonnes" | "ton" | "tons" => u(Mass, 1000.0, "t"),
        "s" | "sec" | "secs" | "second" | "seconds" => u(Time, 1.0, "s"),
        "ms" | "millisecond" | "milliseconds" => u(Time, 0.001, "ms"),
        "min" | "mins" | "minute" | "minutes" => u(Time, 60.0, "min"),
        "h" | "hr" | "hrs" | "hour" | "hours" => u(Time, 3600.0, "h"),
        "day" | "days" => u(Time, 86400.0, "days"),
        "week" | "weeks" | "wk" => u(Time, 604800.0, "weeks"),
        "month" | "months" => u(Time, 2629800.0, "months"),
        "year" | "years" | "yr" | "yrs" => u(Time, 31557600.0, "years"),
        "l" | "L" | "liter" | "liters" | "litre" | "litres" => u(Volume, 1.0, "L"),
        "ml" | "mL" | "milliliter" | "milliliters" => u(Volume, 0.001, "mL"),
        "gal" | "gallon" | "gallons" => u(Volume, 3.785411784, "gal"),
        "qt" | "quart" | "quarts" => u(Volume, 0.946352946, "qt"),
        "pt" | "pint" | "pints" => u(Volume, 0.473176473, "pt"),
        "cup" | "cups" => u(Volume, 0.2365882365, "cups"),
        "floz" => u(Volume, 0.0295735295625, "floz"),
        "tbsp" => u(Volume, 0.01478676478125, "tbsp"),
        "tsp" => u(Volume, 0.00492892159375, "tsp"),
        "b" | "B" | "byte" | "bytes" => u(Data, 1.0, "B"),
        "kb" | "KB" | "kB" => u(Data, 1e3, "KB"),
        "mb" | "MB" => u(Data, 1e6, "MB"),
        "gb" | "GB" => u(Data, 1e9, "GB"),
        "tb" | "TB" => u(Data, 1e12, "TB"),
        "KiB" | "kib" => u(Data, 1024.0, "KiB"),
        "MiB" | "mib" => u(Data, 1048576.0, "MiB"),
        "GiB" | "gib" => u(Data, 1073741824.0, "GiB"),
        "TiB" | "tib" => u(Data, 1099511627776.0, "TiB"),
        "bit" | "bits" => u(Data, 0.125, "bits"),
        "deg" | "degree" | "degrees" => u(Angle, std::f64::consts::PI / 180.0, "deg"),
        "rad" | "radian" | "radians" => u(Angle, 1.0, "rad"),
        "acre" | "acres" => u(Area, 4046.8564224, "acres"),
        "ha" | "hectare" | "hectares" => u(Area, 10000.0, "ha"),
        "sqm" | "m2" => u(Area, 1.0, "m²"),
        "sqft" | "ft2" => u(Area, 0.09290304, "ft²"),
        "sqkm" | "km2" => u(Area, 1e6, "km²"),
        "mph" => u(Speed, 0.44704, "mph"),
        "kph" | "kmh" => u(Speed, 1.0 / 3.6, "km/h"),
        "mps" => u(Speed, 1.0, "m/s"),
        "knot" | "knots" | "kn" => u(Speed, 0.514444, "knots"),
        "degC" | "C" | "c" | "celsius" | "°C" => Some(Unit { kind: Temp, factor: 1.0, offset: 273.15, name: "°C".into() }),
        "degF" | "F" | "f" | "fahrenheit" | "°F" => Some(Unit { kind: Temp, factor: 5.0 / 9.0, offset: 273.15 - 32.0 * 5.0 / 9.0, name: "°F".into() }),
        "K" | "kelvin" => Some(Unit { kind: Temp, factor: 1.0, offset: 0.0, name: "K".into() }),
        _ => None,
    }
}

#[derive(Clone, Debug)]
struct Val {
    n: f64,
    u: Option<Unit>,
}
impl Val {
    fn num(n: f64) -> Val {
        Val { n, u: None }
    }
    fn base(&self) -> f64 {
        match &self.u {
            Some(u) => self.n * u.factor + u.offset,
            None => self.n,
        }
    }
    fn to(&self, u: &Unit) -> Option<Val> {
        let from = self.u.as_ref()?;
        if from.kind != u.kind {
            return None;
        }
        Some(Val { n: (self.base() - u.offset) / u.factor, u: Some(u.clone()) })
    }
}

// ------------------------------------------------------------------ tokens
#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Id(String),
    Op(char),
}

fn lex(s: &str) -> Option<Vec<Tok>> {
    let c: Vec<char> = s.chars().collect();
    let mut i = 0;
    let mut out = vec![];
    while i < c.len() {
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
        } else if ch.is_ascii_digit() || (ch == '.' && c.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            let st = i;
            while i < c.len() && (c[i].is_ascii_digit() || c[i] == '.' || (c[i] == ',' && c.get(i + 1).is_some_and(|d| d.is_ascii_digit()) && c.get(i + 2).is_some_and(|d| d.is_ascii_digit()) && c.get(i + 3).is_some_and(|d| d.is_ascii_digit()) && !c.get(i + 4).is_some_and(|d| d.is_ascii_digit()))) {
                i += 1;
            }
            // exponent: 1e5, 2.5e-3
            if i < c.len() && (c[i] == 'e' || c[i] == 'E') && (c.get(i + 1).is_some_and(|d| d.is_ascii_digit()) || (matches!(c.get(i + 1), Some('-') | Some('+')) && c.get(i + 2).is_some_and(|d| d.is_ascii_digit()))) {
                i += 2;
                while i < c.len() && c[i].is_ascii_digit() {
                    i += 1;
                }
            }
            let txt: String = c[st..i].iter().filter(|x| **x != ',').collect();
            out.push(Tok::Num(txt.parse().ok()?));
        } else if ch.is_alphabetic() || ch == '°' || ch == 'µ' || ch == '_' {
            let st = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '°' || c[i] == '_') {
                i += 1;
            }
            out.push(Tok::Id(c[st..i].iter().collect()));
        } else if "+-*/^%()!,×÷$€£¥−".contains(ch) {
            let op = match ch {
                '×' => '*',
                '÷' => '/',
                '−' => '-',
                o => o,
            };
            if matches!(op, '$' | '€' | '£' | '¥') {
                out.push(Tok::Id(op.to_string()));
            } else {
                out.push(Tok::Op(op));
            }
            i += 1;
        } else {
            return None;
        }
    }
    Some(out)
}

struct P<'a> {
    t: Vec<Tok>,
    i: usize,
    rates: &'a HashMap<String, f64>,
    used_unit: bool,
    used_money: bool,
}

impl<'a> P<'a> {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i)
    }
    fn peek_at(&self, k: usize) -> Option<&Tok> {
        self.t.get(self.i + k)
    }
    fn eat_op(&mut self, o: char) -> bool {
        if self.peek() == Some(&Tok::Op(o)) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn is_id(&self, k: usize, words: &[&str]) -> bool {
        matches!(self.peek_at(k), Some(Tok::Id(s)) if words.contains(&s.to_lowercase().as_str()))
    }

    fn unit_here(&self, k: usize) -> Option<Unit> {
        match self.peek_at(k) {
            Some(Tok::Id(s)) => {
                // "deg C" / "deg F"
                if s == "deg" {
                    if let Some(Tok::Id(n)) = self.peek_at(k + 1) {
                        if n == "C" || n == "F" || n == "c" || n == "f" {
                            return unit(&format!("deg{}", n.to_uppercase()), self.rates);
                        }
                    }
                }
                unit(s, self.rates)
            }
            _ => None,
        }
    }
    fn take_unit(&mut self) -> Option<Unit> {
        let u = self.unit_here(0)?;
        if matches!(self.peek(), Some(Tok::Id(s)) if s == "deg") && matches!(self.peek_at(1), Some(Tok::Id(n)) if n.len() == 1) {
            self.i += 1;
        }
        self.i += 1;
        Some(u)
    }

    fn full(&mut self) -> Option<Val> {
        let v = self.expr()?;
        // conversion: "... to unit" / "... in unit" / "... as unit"
        if self.is_id(0, &["to", "in", "as", "into"]) {
            self.i += 1;
            let u = self.take_unit()?;
            self.used_unit = true;
            if u.kind == Kind::Money {
                self.used_money = true;
            }
            let r = v.to(&u)?;
            return if self.i == self.t.len() { Some(r) } else { None };
        }
        if self.i == self.t.len() { Some(v) } else { None }
    }

    fn expr(&mut self) -> Option<Val> {
        let mut a = self.term()?;
        loop {
            let op = match self.peek() {
                Some(Tok::Op('+')) => '+',
                Some(Tok::Op('-')) => '-',
                _ => break,
            };
            self.i += 1;
            let b = self.term()?;
            a = add(a, b, op == '-')?;
        }
        Some(a)
    }

    fn term(&mut self) -> Option<Val> {
        let mut a = self.power()?;
        loop {
            match self.peek() {
                Some(Tok::Op('*')) => {
                    self.i += 1;
                    let b = self.power()?;
                    a = mul(a, b)?;
                }
                Some(Tok::Op('/')) => {
                    self.i += 1;
                    let b = self.power()?;
                    a = div(a, b)?;
                }
                Some(Tok::Id(s)) if s == "mod" => {
                    self.i += 1;
                    let b = self.power()?;
                    if a.u.is_some() || b.u.is_some() {
                        return None;
                    }
                    a = Val::num(a.n.rem_euclid(b.n));
                }
                // implicit multiplication: 2pi, 2(3+1), 3 sqrt(4)
                Some(Tok::Op('(')) => {
                    let b = self.power()?;
                    a = mul(a, b)?;
                }
                Some(Tok::Id(s)) if !matches!(s.to_lowercase().as_str(), "to" | "in" | "as" | "into" | "of") && self.unit_here(0).is_none() => {
                    let b = self.power()?;
                    a = mul(a, b)?;
                }
                _ => break,
            }
        }
        Some(a)
    }

    fn power(&mut self) -> Option<Val> {
        let a = self.unary()?;
        if self.eat_op('^') {
            let b = self.power_rhs()?;
            if a.u.is_some() || b.u.is_some() {
                return None;
            }
            return Some(Val::num(a.n.powf(b.n)));
        }
        Some(a)
    }
    fn power_rhs(&mut self) -> Option<Val> {
        if self.eat_op('-') {
            let v = self.power_rhs()?;
            return Some(Val { n: -v.n, u: v.u });
        }
        self.power()
    }

    fn unary(&mut self) -> Option<Val> {
        if self.eat_op('-') {
            let v = self.unary()?;
            return Some(Val { n: -v.n, u: v.u });
        }
        if self.eat_op('+') {
            return self.unary();
        }
        self.postfix()
    }

    fn postfix(&mut self) -> Option<Val> {
        let mut v = self.primary()?;
        loop {
            if self.peek() == Some(&Tok::Op('%')) {
                self.i += 1;
                // "x% of y"
                if self.is_id(0, &["of"]) {
                    self.i += 1;
                    let y = self.power()?;
                    v = Val { n: v.n / 100.0 * y.n, u: y.u };
                } else {
                    v = Val { n: v.n / 100.0, u: v.u };
                }
            } else if self.peek() == Some(&Tok::Op('!')) {
                self.i += 1;
                if v.u.is_some() || v.n < 0.0 || v.n.fract() != 0.0 || v.n > 170.0 {
                    return None;
                }
                v = Val::num((1..=v.n as u64).map(|x| x as f64).product());
            } else {
                break;
            }
        }
        Some(v)
    }

    fn primary(&mut self) -> Option<Val> {
        match self.peek().cloned()? {
            Tok::Num(n) => {
                self.i += 1;
                // A unit right after a number: "5 km", "20°C". "in" is the inch only when no unit follows it.
                if let Some(Tok::Id(s)) = self.peek() {
                    let s = s.clone();
                    let conversion_word = matches!(s.to_lowercase().as_str(), "in" | "to" | "as" | "into") && self.unit_here(1).is_some();
                    if !conversion_word {
                        if let Some(u) = self.unit_here(0) {
                            // Single-letter temperature / time units only directly after a number.
                            self.take_unit();
                            self.used_unit = true;
                            if u.kind == Kind::Money {
                                self.used_money = true;
                            }
                            return Some(Val { n, u: Some(u) });
                        }
                    }
                }
                Some(Val::num(n))
            }
            Tok::Op('(') => {
                self.i += 1;
                let v = self.expr()?;
                if !self.eat_op(')') {
                    return None;
                }
                Some(v)
            }
            Tok::Id(s) => {
                // Currency symbol before a number: $5, €20
                if matches!(s.as_str(), "$" | "€" | "£" | "¥") {
                    self.i += 1;
                    let Some(Tok::Num(n)) = self.peek().cloned() else { return None };
                    self.i += 1;
                    let u = unit(&s, self.rates)?;
                    self.used_unit = true;
                    self.used_money = true;
                    return Some(Val { n, u: Some(u) });
                }
                let lower = s.to_lowercase();
                let c = match lower.as_str() {
                    "pi" | "π" => Some(std::f64::consts::PI),
                    "e" => Some(std::f64::consts::E),
                    "tau" => Some(std::f64::consts::TAU),
                    "phi" => Some(1.618033988749895),
                    _ => None,
                };
                if let Some(c) = c {
                    self.i += 1;
                    return Some(Val::num(c));
                }
                if self.peek_at(1) == Some(&Tok::Op('(')) {
                    self.i += 2;
                    let mut args = vec![self.expr()?];
                    while self.eat_op(',') {
                        args.push(self.expr()?);
                    }
                    if !self.eat_op(')') {
                        return None;
                    }
                    return func(&lower, args);
                }
                None
            }
            _ => None,
        }
    }
}

fn add(a: Val, b: Val, sub: bool) -> Option<Val> {
    let sign = if sub { -1.0 } else { 1.0 };
    match (&a.u, &b.u) {
        (None, None) => Some(Val::num(a.n + sign * b.n)),
        (Some(ua), Some(_)) => {
            let b2 = b.to(ua)?;
            Some(Val { n: a.n + sign * b2.n, u: a.u })
        }
        // 5 km + 3 -> 8 km (mathjs would refuse; be friendly)
        (Some(_), None) => Some(Val { n: a.n + sign * b.n, u: a.u }),
        (None, Some(_)) => Some(Val { n: a.n + sign * b.n, u: b.u }),
    }
}
fn mul(a: Val, b: Val) -> Option<Val> {
    match (&a.u, &b.u) {
        (Some(_), Some(_)) => None,
        (Some(_), None) => Some(Val { n: a.n * b.n, u: a.u }),
        (None, Some(_)) => Some(Val { n: a.n * b.n, u: b.u }),
        (None, None) => Some(Val::num(a.n * b.n)),
    }
}
fn div(a: Val, b: Val) -> Option<Val> {
    match (&a.u, &b.u) {
        (Some(ua), Some(_)) => {
            let b2 = b.to(ua)?;
            Some(Val::num(a.n / b2.n))
        }
        (Some(_), None) => Some(Val { n: a.n / b.n, u: a.u }),
        (None, Some(_)) => None,
        (None, None) => Some(Val::num(a.n / b.n)),
    }
}

fn func(name: &str, args: Vec<Val>) -> Option<Val> {
    let angle = |v: &Val| -> Option<f64> {
        match &v.u {
            None => Some(v.n),
            Some(u) if u.kind == Kind::Angle => Some(v.base()),
            _ => None,
        }
    };
    let plain = |v: &Val| if v.u.is_none() { Some(v.n) } else { None };
    let x = args.first()?;
    let r = match (name, args.len()) {
        ("sqrt", 1) => plain(x)?.sqrt(),
        ("cbrt", 1) => plain(x)?.cbrt(),
        ("abs", 1) => return Some(Val { n: x.n.abs(), u: x.u.clone() }),
        ("round", 1) => return Some(Val { n: x.n.round(), u: x.u.clone() }),
        ("round", 2) => {
            let p = 10f64.powi(plain(&args[1])? as i32);
            return Some(Val { n: (x.n * p).round() / p, u: x.u.clone() });
        }
        ("floor", 1) => return Some(Val { n: x.n.floor(), u: x.u.clone() }),
        ("ceil", 1) => return Some(Val { n: x.n.ceil(), u: x.u.clone() }),
        ("sin", 1) => angle(x)?.sin(),
        ("cos", 1) => angle(x)?.cos(),
        ("tan", 1) => angle(x)?.tan(),
        ("asin", 1) => plain(x)?.asin(),
        ("acos", 1) => plain(x)?.acos(),
        ("atan", 1) => plain(x)?.atan(),
        ("ln", 1) | ("log", 1) => plain(x)?.ln(),
        ("log", 2) => plain(x)?.ln() / plain(&args[1])?.ln(),
        ("log10", 1) => plain(x)?.log10(),
        ("log2", 1) => plain(x)?.log2(),
        ("exp", 1) => plain(x)?.exp(),
        ("pow", 2) => plain(x)?.powf(plain(&args[1])?),
        ("min", _) => args.iter().map(plain).collect::<Option<Vec<f64>>>()?.into_iter().fold(f64::INFINITY, f64::min),
        ("max", _) => args.iter().map(plain).collect::<Option<Vec<f64>>>()?.into_iter().fold(f64::NEG_INFINITY, f64::max),
        _ => return None,
    };
    Some(Val::num(r))
}

// ------------------------------------------------------------------ formatting
/// Up to `sig` significant digits, no trailing zeros; exponent form for huge or tiny numbers.
pub fn fmt_num(n: f64, sig: usize) -> String {
    if n == 0.0 {
        return "0".into();
    }
    let a = n.abs();
    if a >= 1e15 || a < 1e-9 {
        let s = format!("{:.*e}", sig.saturating_sub(1), n);
        let (m, e) = s.split_once('e').unwrap_or((&s, "0"));
        let m = if m.contains('.') { m.trim_end_matches('0').trim_end_matches('.') } else { m };
        let e: i32 = e.parse().unwrap_or(0);
        return format!("{m}e{}{e}", if e >= 0 { "+" } else { "" });
    }
    let digits_before = a.log10().floor() as i32 + 1;
    let decimals = (sig as i32 - digits_before).clamp(0, 20) as usize;
    let s = format!("{:.*}", decimals, n);
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

fn group_thousands(s: &str) -> String {
    let (sign, rest) = if let Some(r) = s.strip_prefix('-') { ("-", r) } else { ("", s) };
    let (int, frac) = rest.split_once('.').map(|(a, b)| (a, Some(b))).unwrap_or((rest, None));
    let mut out = String::new();
    for (i, ch) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    format!("{sign}{out}{}", frac.map(|f| format!(".{f}")).unwrap_or_default())
}

pub fn evaluate(app: &Flare, q: &str) -> Option<Answer> {
    eval_with(&app.st.rates.data.rates, q)
}

pub fn eval_with(rates: &HashMap<String, f64>, q: &str) -> Option<Answer> {
    let raw = q.trim();
    if raw.is_empty() || raw.len() > 200 {
        return None;
    }
    let has_digit = raw.chars().any(|c| c.is_ascii_digit());
    let words: Vec<String> = raw.split(|c: char| !c.is_alphanumeric()).map(|w| w.to_lowercase()).collect();
    if !has_digit && !words.iter().any(|w| w == "pi" || w == "e") {
        return None;
    }
    if raw.parse::<f64>().is_ok() {
        return None;
    }
    let toks = lex(raw)?;
    let mut p = P { t: toks, i: 0, rates, used_unit: false, used_money: false };
    let v = p.full()?;
    if !v.n.is_finite() {
        return None;
    }
    let (answer, integer) = match &v.u {
        Some(u) if u.kind == Kind::Money => {
            let rounded = (v.n * 100.0).round() / 100.0;
            let s = format!("{:.2}", rounded);
            let s = s.trim_end_matches("00").trim_end_matches('.').to_string();
            (format!("{} {}", group_thousands(&s), u.name), None)
        }
        Some(u) => {
            let sep = if u.name.starts_with('°') { "" } else { " " };
            (format!("{}{sep}{}", fmt_num(v.n, 10), u.name), None)
        }
        None => {
            let s = fmt_num(v.n, 14);
            let int = (v.n.fract() == 0.0 && v.n.abs() < 1e15).then_some(v.n as i64);
            (s, int)
        }
    };
    if answer == raw {
        return None;
    }
    Some(Answer { question: raw.to_string(), answer, integer })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ev(q: &str) -> Option<String> {
        let mut r = HashMap::new();
        r.insert("USD".into(), 1.0);
        r.insert("EUR".into(), 0.5);
        eval_with(&r, q).map(|a| a.answer)
    }
    #[test]
    fn math() {
        assert_eq!(ev("2+2").as_deref(), Some("4"));
        assert_eq!(ev("2 * (3 + 4)").as_deref(), Some("14"));
        assert_eq!(ev("10% of 200").as_deref(), Some("20"));
        assert_eq!(ev("2^10").as_deref(), Some("1024"));
        assert_eq!(ev("1/3").as_deref(), Some("0.33333333333333"));
        assert_eq!(ev("sqrt(16)").as_deref(), Some("4"));
        assert_eq!(ev("2pi").as_deref(), Some("6.2831853071796"));
        assert_eq!(ev("1,000 * 3").as_deref(), Some("3000"));
        assert_eq!(ev("5!").as_deref(), Some("120"));
        assert_eq!(ev("42"), None);
        assert_eq!(ev("windows 11"), None);
        assert_eq!(ev("1password"), None);
    }
    #[test]
    fn units() {
        assert_eq!(ev("5 km to mi").as_deref(), Some("3.106855961 mi"));
        assert_eq!(ev("72 F to C").as_deref(), Some("22.22222222°C"));
        assert_eq!(ev("100 c in f").as_deref(), Some("212°F"));
        assert_eq!(ev("12 in to cm").as_deref(), Some("30.48 cm"));
        assert_eq!(ev("1 GB in MB").as_deref(), Some("1000 MB"));
        assert_eq!(ev("$10 to EUR").as_deref(), Some("5 EUR"));
        assert_eq!(ev("10 eur in usd").as_deref(), Some("20 USD"));
        assert_eq!(ev("2 hours in min").as_deref(), Some("120 min"));
    }
}
