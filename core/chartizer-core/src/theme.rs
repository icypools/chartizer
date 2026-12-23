//! Themes and chart styles (Theme.swift, ChartTypes.swift). The built-in themes are `core/golden/themes.json`.

use crate::ta::{max2, min2};
use crate::Bar;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::OnceLock;

/// The app's base colors (Paper theme); other themes map these to their own.
pub mod palette {
    pub const BLUE: &str = "#2962FF";
    pub const ORANGE: &str = "#FF6D00";
    pub const PURPLE: &str = "#7E57C2";
    pub const TEAL: &str = "#00897B";
    pub const SKY: &str = "#2196F3";
    pub const MAGENTA: &str = "#9C27B0";
    pub const DARK_RED: &str = "#B71C1C";
    pub const GREEN: &str = "#43A047";
    pub const CORAL: &str = "#FF5252";
    pub const PINK: &str = "#EC407A";
    pub const VIOLET: &str = "#7B1FA2";
    pub const CYAN: &str = "#0091EA";
    pub const ROSE: &str = "#C51162";
    pub const AQUA: &str = "#00BFA5";
    pub const BROWN: &str = "#6D4C41";
    pub const UP: &str = "#089981";
    pub const DOWN: &str = "#F23645";
    pub const HIST_UP: &str = "#26A69A";
    pub const HIST_DOWN: &str = "#EF5350";
    pub const HIST_UP_SOFT: &str = "#B2DFDB";
    pub const HIST_DOWN_SOFT: &str = "#FFCDD2";
    pub const GRAY: &str = "#787B86";
    pub const SERIES: [&str; 15] = [BLUE, ORANGE, PURPLE, TEAL, SKY, MAGENTA, DARK_RED, GREEN, CORAL, PINK, VIOLET, CYAN, ROSE, AQUA, BROWN];
    /// Default moving average colors (EMA 20/50/100/200, SMA 20/50/100/200).
    pub const MOVING_AVERAGES: [&str; 8] = ["#7FE85A", "#EE8E3C", "#80EFF2", "#8E8E8E", "#3A8A26", "#DD3333", "#14147F", "#111111"];
    /// Compare lines, in order.
    pub const COMPARES: [&str; 6] = [ORANGE, VIOLET, CYAN, ROSE, AQUA, BROWN];
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartTheme {
    pub id: String,
    pub name: String,
    pub dark: bool,
    #[serde(default)]
    pub monospaced: bool,
    pub background: String,
    pub text: String,
    pub axis: String,
    pub separator: String,
    pub guide: String,
    pub tag: String,
    pub hover: String,
    pub up_body: String,
    pub down_body: String,
    pub up_border: String,
    pub down_border: String,
    pub up_wick: String,
    pub down_wick: String,
    pub line: String,
    pub up: String,
    pub down: String,
    pub vol_up: String,
    pub vol_down: String,
    pub vol_opacity: f64,
    pub hist_up_soft: String,
    pub hist_down_soft: String,
    pub change_up: String,
    pub change_down: String,
    pub series: Vec<String>,
    pub moving_averages: Vec<String>,
    pub profile_up: String,
    pub profile_down: String,
    pub profile_outline: String,
    pub poc: String,
    pub value_area: String,
    /// The extended-hours price line and its tag on daily and longer charts (chart.rs): the built-in themes'.
    /// Read, never written: custom themes and every answer that holds a theme keep
    /// the shape they had, and a custom theme gets `extended_color`'s fallback.
    #[serde(default, skip_serializing)]
    pub extended: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ThemeFamily {
    pub id: String,
    pub name: String,
    pub light: String,
    pub dark: String,
}

#[derive(Deserialize)]
struct ThemeData {
    themes: Vec<ChartTheme>,
    families: Vec<ThemeFamily>,
}

fn data() -> &'static ThemeData {
    static D: OnceLock<ThemeData> = OnceLock::new();
    D.get_or_init(|| serde_json::from_str(include_str!("../../golden/themes.json")).expect("themes.json"))
}

/// The built-in themes, light and dark variants.
pub fn builtin() -> &'static [ChartTheme] {
    &data().themes
}

/// The built-in families, in the order the picker shows them.
pub fn families() -> &'static [ThemeFamily] {
    &data().families
}

/// A built-in theme by id (Paper when unknown).
pub fn named(id: &str) -> &'static ChartTheme {
    builtin().iter().find(|t| t.id == id).unwrap_or(&builtin()[0])
}

impl ChartTheme {
    /// Extended-hours shading: a quiet warm gray, lighter on dark themes.
    pub fn session_tint(&self) -> &'static str {
        if self.dark { "#C9BBA8" } else { "#8A7A66" }
    }

    /// The extended-hours price line's color: the theme's, else an amber that differs from every built-in last-price
    /// color (custom themes made before the token).
    pub fn extended_color(&self) -> &str {
        if !self.extended.is_empty() {
            &self.extended
        } else if self.dark {
            "#FFA726"
        } else {
            "#E07B00"
        }
    }

    /// The family's id: every family has a light and a dark variant.
    pub fn family(&self) -> &str {
        if self.dark {
            self.id.strip_suffix("-dark").unwrap_or(&self.id)
        } else {
            self.id.strip_suffix("-light").unwrap_or(&self.id)
        }
    }

    /// This theme's color for a Paper color; any other color (the user's own) passes through.
    pub fn resolve(&self, hex: &str) -> String {
        if self.id == "paper" {
            return hex.to_string();
        }
        let h = hex.to_uppercase();
        let cycled = |v: &[String], k: usize| v[k % v.len().max(1)].clone();
        let mut hit: Option<String> = None;
        // Later entries win, as in the Swift dictionary.
        for (k, base) in palette::SERIES.iter().enumerate() {
            if *base == h && !self.series.is_empty() {
                hit = Some(cycled(&self.series, k));
            }
        }
        for (k, base) in palette::MOVING_AVERAGES.iter().enumerate() {
            if *base == h && !self.moving_averages.is_empty() {
                hit = Some(cycled(&self.moving_averages, k));
            }
        }
        for (base, v) in [
            (palette::UP, &self.up),
            (palette::DOWN, &self.down),
            (palette::HIST_UP, &self.vol_up),
            (palette::HIST_DOWN, &self.vol_down),
            (palette::HIST_UP_SOFT, &self.hist_up_soft),
            (palette::HIST_DOWN_SOFT, &self.hist_down_soft),
            (palette::GRAY, &self.guide),
        ] {
            if base == h {
                hit = Some(v.clone());
            }
        }
        hit.unwrap_or_else(|| hex.to_string())
    }

    /// The candle colors to draw with: a style field still at its shipped default takes the theme's color.
    pub fn apply(&self, s: &ChartStyle) -> ChartStyle {
        let d = ChartStyle::default();
        let mut o = s.clone();
        let pick = |cur: &str, def: &str, v: &str| if cur.to_uppercase() == def.to_uppercase() { v.to_string() } else { cur.to_string() };
        o.up_body = pick(&s.up_body, &d.up_body, &self.up_body);
        o.down_body = pick(&s.down_body, &d.down_body, &self.down_body);
        o.up_border = pick(&s.up_border, &d.up_border, &self.up_border);
        o.down_border = pick(&s.down_border, &d.down_border, &self.down_border);
        o.up_wick = pick(&s.up_wick, &d.up_wick, &self.up_wick);
        o.down_wick = pick(&s.down_wick, &d.down_wick, &self.down_wick);
        o.line_color = pick(&s.line_color, &d.line_color, &self.line);
        o.up_color = pick(&s.up_color, &d.up_color, &self.up);
        o.down_color = pick(&s.down_color, &d.down_color, &self.down);
        o
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChartType {
    #[serde(rename = "Bars")]
    Bars,
    #[serde(rename = "Candles")]
    Candles,
    #[serde(rename = "Hollow candles")]
    Hollow,
    #[serde(rename = "Heikin-Ashi")]
    HeikinAshi,
    #[serde(rename = "Volume candles")]
    VolumeCandles,
    #[serde(rename = "Line")]
    Line,
    #[serde(rename = "Line with markers")]
    LineMarkers,
    #[serde(rename = "Step line")]
    Step,
    #[serde(rename = "Area")]
    Area,
    #[serde(rename = "HLC area")]
    HlcArea,
    #[serde(rename = "Baseline")]
    Baseline,
    #[serde(rename = "Columns")]
    Columns,
    #[serde(rename = "High-low")]
    HighLow,
}

impl ChartType {
    pub const ALL: [ChartType; 13] = [
        ChartType::Bars,
        ChartType::Candles,
        ChartType::Hollow,
        ChartType::HeikinAshi,
        ChartType::VolumeCandles,
        ChartType::Line,
        ChartType::LineMarkers,
        ChartType::Step,
        ChartType::Area,
        ChartType::HlcArea,
        ChartType::Baseline,
        ChartType::Columns,
        ChartType::HighLow,
    ];
    pub fn name(self) -> &'static str {
        match self {
            ChartType::Bars => "Bars",
            ChartType::Candles => "Candles",
            ChartType::Hollow => "Hollow candles",
            ChartType::HeikinAshi => "Heikin-Ashi",
            ChartType::VolumeCandles => "Volume candles",
            ChartType::Line => "Line",
            ChartType::LineMarkers => "Line with markers",
            ChartType::Step => "Step line",
            ChartType::Area => "Area",
            ChartType::HlcArea => "HLC area",
            ChartType::Baseline => "Baseline",
            ChartType::Columns => "Columns",
            ChartType::HighLow => "High-low",
        }
    }
    /// The name the pickers and menus show, in Title Case ("Hollow Candles"); `name` stays the saved one.
    pub fn label(self) -> &'static str {
        match self {
            ChartType::Hollow => "Hollow Candles",
            ChartType::VolumeCandles => "Volume Candles",
            ChartType::LineMarkers => "Line with Markers",
            ChartType::Step => "Step Line",
            ChartType::HlcArea => "HLC Area",
            ChartType::HighLow => "High-Low",
            t => t.name(),
        }
    }
    pub fn from_name(s: &str) -> Option<ChartType> {
        Self::ALL.into_iter().find(|t| t.name() == s)
    }
    pub fn uses_line(self) -> bool {
        matches!(self, ChartType::Line | ChartType::LineMarkers | ChartType::Step | ChartType::Area | ChartType::HlcArea | ChartType::Baseline)
    }
}

/// The price series' look; saved in settings.json and in each layout.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartStyle {
    #[serde(rename = "type")]
    pub kind: ChartType,
    pub up_body: String,
    pub down_body: String,
    pub up_border: String,
    pub down_border: String,
    pub up_wick: String,
    pub down_wick: String,
    pub show_body: bool,
    pub show_border: bool,
    pub show_wick: bool,
    /// Bars, columns, hollow candles, high-low and baseline use these.
    pub up_color: String,
    pub down_color: String,
    /// Bars, high-low and baseline in the line color with gray fills instead of up/down colors.
    pub mono_bars: bool,
    /// Width of candle bodies and bars as a share of the space per bar.
    pub thickness: f64,
    pub line_color: String,
    pub line_width: f64,
    /// Fill under area / HLC area / baseline charts.
    pub area_opacity: f64,
    /// Baseline level as a share of the visible price range (0.5 = middle).
    pub baseline_level: f64,
}

impl Default for ChartStyle {
    fn default() -> Self {
        ChartStyle {
            kind: ChartType::Candles,
            up_body: "#FFFFFF".into(),
            down_body: "#000000".into(),
            up_border: "#000000".into(),
            down_border: "#000000".into(),
            up_wick: "#000000".into(),
            down_wick: "#000000".into(),
            show_body: true,
            show_border: true,
            show_wick: true,
            up_color: "#089981".into(),
            down_color: "#F23645".into(),
            mono_bars: true,
            thickness: 0.7,
            line_color: "#000000".into(),
            line_width: 1.5,
            area_opacity: 0.15,
            baseline_level: 0.5,
        }
    }
}

impl ChartStyle {
    /// Old settings files may lack newer keys, or hold a value of the wrong type: what's there and valid is used,
    /// defaults for the rest.
    pub fn from_value(v: &Value) -> ChartStyle {
        let mut s = ChartStyle::default();
        let st = |k: &str, d: &mut String| {
            if let Some(x) = v.get(k).and_then(|x| x.as_str()) {
                *d = x.to_string();
            }
        };
        let b = |k: &str, d: &mut bool| {
            if let Some(x) = v.get(k).and_then(|x| x.as_bool()) {
                *d = x;
            }
        };
        let n = |k: &str, d: &mut f64| {
            if let Some(x) = v.get(k).and_then(|x| x.as_f64()) {
                *d = x;
            }
        };
        if let Some(t) = v.get("type").and_then(|x| x.as_str()).and_then(ChartType::from_name) {
            s.kind = t;
        }
        st("upBody", &mut s.up_body);
        st("downBody", &mut s.down_body);
        st("upBorder", &mut s.up_border);
        st("downBorder", &mut s.down_border);
        st("upWick", &mut s.up_wick);
        st("downWick", &mut s.down_wick);
        b("showBody", &mut s.show_body);
        b("showBorder", &mut s.show_border);
        b("showWick", &mut s.show_wick);
        st("upColor", &mut s.up_color);
        st("downColor", &mut s.down_color);
        n("thickness", &mut s.thickness);
        st("lineColor", &mut s.line_color);
        n("lineWidth", &mut s.line_width);
        n("areaOpacity", &mut s.area_opacity);
        n("baselineLevel", &mut s.baseline_level);
        b("monoBars", &mut s.mono_bars);
        s
    }
}

impl<'de> Deserialize<'de> for ChartStyle {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(ChartStyle::from_value(&Value::deserialize(d)?))
    }
}

/// Heikin-Ashi bars: averaged candles that smooth out noise (drawing only; the axis keeps the real close).
pub fn heikin_ashi(b: &[Bar]) -> Vec<Bar> {
    let mut out: Vec<Bar> = Vec::with_capacity(b.len());
    for (i, x) in b.iter().enumerate() {
        let c = (x.open + x.high + x.low + x.close) / 4.0;
        let o = if i == 0 { (x.open + x.close) / 2.0 } else { (out[i - 1].open + out[i - 1].close) / 2.0 };
        out.push(Bar { time: x.time, open: o, high: max2(max2(x.high, o), c), low: min2(min2(x.low, o), c), close: c, volume: x.volume });
    }
    out
}

/// True when most of the last 200 bars have no range: a close-only feed, drawn as a line whatever the type.
/// `real_candles`: crypto and perpetual markets, whose single-trade minutes are real candles.
pub fn is_close_only(bars: &[Bar], real_candles: bool) -> bool {
    let last = &bars[bars.len().saturating_sub(200)..];
    let flat = last.iter().filter(|b| b.high == b.low).count();
    !real_candles && !last.is_empty() && flat as f64 / last.len() as f64 > 0.8
}

/// A fixed price range as a stretch and shift of the auto-fitted one.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PriceScale {
    pub stretch: f64,
    #[serde(default)]
    pub shift: f64,
}

impl PriceScale {
    pub fn apply(&self, lo: f64, hi: f64) -> (f64, f64) {
        let h = hi - lo;
        let mid = (hi + lo) / 2.0 + self.shift * h;
        let half = h * self.stretch / 2.0;
        (mid - half, mid + half)
    }
}

// MARK: - Custom themes (Theme.swift CustomTheme / CustomThemes)

/// Custom theme ids start with this; their variants are `<id>-light` and `<id>-dark`.
pub const CUSTOM_PREFIX: &str = "custom-";

/// A theme the person made: a light and a dark variant, started from a built-in or another custom theme. Saved as an
/// array of these in themes.json (the Swift app's shape: `{"id","name","light":ChartTheme,"dark":ChartTheme}`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CustomTheme {
    pub id: String,
    pub name: String,
    pub light: ChartTheme,
    pub dark: ChartTheme,
    /// The family it was made from, for "Reset colors" (the Swift app doesn't keep it; Paper when missing).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
}

/// Editable colors: key (also the export key), title and group, in the editor's order.
pub const COLOR_KEYS: [(&str, &str, &str); 27] = [
    ("background", "Background", "Chart"),
    ("text", "Text", "Chart"),
    ("axis", "Grid Lines", "Chart"),
    ("separator", "Pane Dividers", "Chart"),
    ("guide", "Crosshair and Guides", "Chart"),
    ("tag", "Price Tags", "Chart"),
    ("hover", "Hover", "Chart"),
    ("upBody", "Up Candle Body", "Candles"),
    ("downBody", "Down Candle Body", "Candles"),
    ("upBorder", "Up Candle Border", "Candles"),
    ("downBorder", "Down Candle Border", "Candles"),
    ("upWick", "Up Wick", "Candles"),
    ("downWick", "Down Wick", "Candles"),
    ("line", "Line Chart", "Candles"),
    ("up", "Up (Signals, Bars)", "Candles"),
    ("down", "Down (Signals, Bars)", "Candles"),
    ("volUp", "Volume Up", "Volume"),
    ("volDown", "Volume Down", "Volume"),
    ("histUpSoft", "Histogram Up, Faded", "Volume"),
    ("histDownSoft", "Histogram Down, Faded", "Volume"),
    ("changeUp", "Change Up (Legend)", "Volume"),
    ("changeDown", "Change Down (Legend)", "Volume"),
    ("profileUp", "Profile Up", "Volume Profile"),
    ("profileDown", "Profile Down", "Volume Profile"),
    ("profileOutline", "Profile Outline", "Volume Profile"),
    ("poc", "Point of Control", "Volume Profile"),
    ("valueArea", "Value Area", "Volume Profile"),
];

/// "#abc", "abc123", " #AABBCC " → "#AABBCC"; None when it isn't a 3- or 6-digit hex color.
pub fn normalized_hex(s: &str) -> Option<String> {
    // Swift's CharacterSet.whitespaces (space separators and tab, not newlines) and Character.isHexDigit (fullwidth too).
    let space = crate::watchlist::is_swift_space;
    let hex = |c: char| c.is_ascii_hexdigit() || matches!(c, '\u{ff10}'..='\u{ff19}' | '\u{ff21}'..='\u{ff26}' | '\u{ff41}'..='\u{ff46}');
    let mut h: Vec<char> = s.trim_matches(space).to_uppercase().chars().collect();
    if h.first() == Some(&'#') {
        h.remove(0);
    }
    if h.len() == 3 {
        h = h.iter().flat_map(|&c| [c, c]).collect();
    }
    (h.len() == 6 && h.iter().all(|&c| hex(c))).then(|| format!("#{}", h.iter().collect::<String>()))
}

impl ChartTheme {
    fn color_mut(&mut self, key: &str) -> Option<&mut String> {
        Some(match key {
            "background" => &mut self.background,
            "text" => &mut self.text,
            "axis" => &mut self.axis,
            "separator" => &mut self.separator,
            "guide" => &mut self.guide,
            "tag" => &mut self.tag,
            "hover" => &mut self.hover,
            "upbody" => &mut self.up_body,
            "downbody" => &mut self.down_body,
            "upborder" => &mut self.up_border,
            "downborder" => &mut self.down_border,
            "upwick" => &mut self.up_wick,
            "downwick" => &mut self.down_wick,
            "line" => &mut self.line,
            "up" => &mut self.up,
            "down" => &mut self.down,
            "volup" => &mut self.vol_up,
            "voldown" => &mut self.vol_down,
            "histupsoft" => &mut self.hist_up_soft,
            "histdownsoft" => &mut self.hist_down_soft,
            "changeup" => &mut self.change_up,
            "changedown" => &mut self.change_down,
            "profileup" => &mut self.profile_up,
            "profiledown" => &mut self.profile_down,
            "profileoutline" => &mut self.profile_outline,
            "poc" => &mut self.poc,
            "valuearea" => &mut self.value_area,
            _ => return None,
        })
    }

    /// Sets colors by key ("background", "ma1"…"ma8", "series1"…"series15"); returns the keys it didn't take
    /// (unknown, or not a hex color).
    pub fn apply_colors(&mut self, colors: &serde_json::Map<String, Value>) -> Vec<String> {
        let mut unknown = vec![];
        for (k, v) in colors {
            let Some(hex) = v.as_str().and_then(normalized_hex) else {
                unknown.push(k.clone());
                continue;
            };
            let lk = k.to_lowercase();
            let idx = |p: &str, n: usize| lk.strip_prefix(p).and_then(|r| r.parse::<usize>().ok()).filter(|i| (1..=n).contains(i));
            if let Some(f) = self.color_mut(&lk) {
                *f = hex;
            } else if let Some(i) = idx("ma", 8) {
                while self.moving_averages.len() < 8 {
                    self.moving_averages.push("#888888".into());
                }
                self.moving_averages[i - 1] = hex;
            } else if let Some(i) = idx("series", 15) {
                while self.series.len() < 15 {
                    self.series.push(palette::SERIES[self.series.len()].into());
                }
                self.series[i - 1] = hex;
            } else {
                unknown.push(k.clone());
            }
        }
        unknown
    }

    /// Every editable color by key (the export's color sets).
    pub fn colors(&self) -> serde_json::Map<String, Value> {
        let mut t = self.clone();
        let mut m = serde_json::Map::new();
        for (k, _, _) in COLOR_KEYS {
            m.insert(k.into(), Value::String(t.color_mut(&k.to_lowercase()).cloned().unwrap_or_default()));
        }
        for (i, c) in self.moving_averages.iter().enumerate() {
            m.insert(format!("ma{}", i + 1), Value::String(c.clone()));
        }
        for (i, c) in self.series.iter().enumerate() {
            m.insert(format!("series{}", i + 1), Value::String(c.clone()));
        }
        m
    }
}

impl CustomTheme {
    /// Variant ids follow the family id (`<id>-light`, `<id>-dark`) so `ChartTheme::family` finds the family.
    pub fn normalize(&mut self) {
        // Not saved with custom themes (see ChartTheme::extended): the same fallback before and after a reload.
        self.light.extended.clear();
        self.dark.extended.clear();
        self.light.id = format!("{}-light", self.id);
        self.light.dark = false;
        self.light.name = format!("{} Light", self.name);
        self.dark.id = format!("{}-dark", self.id);
        self.dark.dark = true;
        self.dark.name = format!("{} Dark", self.name);
    }

    pub fn variant(&self, dark: bool) -> &ChartTheme {
        if dark { &self.dark } else { &self.light }
    }

    pub fn variant_mut(&mut self, dark: bool) -> &mut ChartTheme {
        if dark { &mut self.dark } else { &mut self.light }
    }

    /// What to ask before deleting it or resetting its colors: {delete, reset}, each {title, message, button}.
    fn ask(&self) -> Value {
        serde_json::json!({
            "delete": {"title": crate::words::named("deleteNamed", &self.name), "message": "Charts using it go back to Paper.", "button": crate::words::w("delete")},
            "reset": {"title": "Reset Colors?", "message": "Every color goes back to the theme it was made from.", "button": "Reset"},
        })
    }

    /// The editor's view: id, name, base, each variant with its colors by key, and its "ask".
    pub fn to_view(&self) -> Value {
        let v = |t: &ChartTheme| serde_json::json!({"id": t.id, "name": t.name, "monospaced": t.monospaced, "colors": t.colors(), "background": t.background, "up": t.up_body, "down": t.down_body, "line": t.line});
        serde_json::json!({"id": self.id, "name": self.name, "base": self.base.clone().unwrap_or_else(|| "paper".into()), "light": v(&self.light), "dark": v(&self.dark), "ask": self.ask()})
    }
}

/// The editor's color groups: `[{"group","keys":[{"key","title"}]}]`, then moving averages (ma1…8) and series (series1…15), which show as
/// rows of swatches ("swatches": true) rather than a row per color.
pub fn color_keys_json() -> Value {
    let mut groups: Vec<Value> = vec![];
    for g in ["Chart", "Candles", "Volume", "Volume Profile"] {
        let keys: Vec<Value> = COLOR_KEYS.iter().filter(|e| e.2 == g).map(|e| serde_json::json!({"key": e.0, "title": e.1})).collect();
        groups.push(serde_json::json!({"group": g, "keys": keys}));
    }
    let ma: Vec<Value> = (1..=8).map(|i| serde_json::json!({"key": format!("ma{i}"), "title": format!("Moving Average {i}")})).collect();
    let se: Vec<Value> = (1..=15).map(|i| serde_json::json!({"key": format!("series{i}"), "title": format!("Color {i}")})).collect();
    groups.push(serde_json::json!({"group": "Moving Averages", "keys": ma, "swatches": true}));
    groups.push(serde_json::json!({"group": "Indicator and Compare Colors", "keys": se, "swatches": true}));
    Value::Array(groups)
}

/// The words of the theme list and the theme editor, the same in every app ({name} stands for a theme's name).
pub fn ui_words() -> Value {
    Value::Object(crate::words::with_shared(THEME_WORDS, THEME_SHARED))
}

const THEME_WORDS: &[(&str, &str)] = &[
    ("back", "Themes"),
    ("tile", "{name} Theme"),
    ("copyName", "{name} Custom"),
    ("system", "Each theme has a light and a dark version; the chart switches with the system's light and dark mode."),
    ("alwaysLight", "The app stays light, whatever the system's mode."),
    ("alwaysDark", "The app stays dark, whatever the system's mode."),
    ("customThemes", "Custom Themes"),
    ("customHelp", "Your own themes, each with a light and a dark variant. Saved with your settings."),
    ("newTheme", "New Theme"),
    ("newFrom", "New Theme From"),
    ("newHelp", "Start a theme of your own from the current one"),
    ("defaultName", "My Theme"),
    ("edit", "Edit Theme"),
    ("editItem", "Edit…"),
    ("editHelp", "Edit {name}"),
    ("use", "Use This Theme"),
    ("inUse", "In Use"),
    ("customizeCopy", "Customize a Copy…"),
    ("actions", "Theme Actions"),
    ("import", "Import Theme…"),
    ("export", "Export…"),
    ("exported", "Theme exported."),
    ("imported", "Imported “{name}”."),
    ("readFailed", "Couldn't read that file."),
    ("saveFailed", "Couldn't save the theme."),
    ("fileType", "Chartizer Theme (JSON)"),
    ("reset", "Reset Colors…"),
    ("delete", "Delete Theme…"),
    ("editing", "Editing"),
    ("light", "Light"),
    ("dark", "Dark"),
    ("note", "Changes save as you make them. While this theme is in use, the chart shows the variant you're editing."),
    ("monospaced", "Monospaced Numbers and Labels"),
    ("deleted", "This theme was deleted."),
    ("customTheme", "Custom Theme"),
    ("importTitle", "Import Theme"),
    ("exportTitle", "Export Theme"),
    ("useButton", "Use"),
    ("inUseBoth", "In use, light and dark"),
    ("useHelp", "As the light and the dark theme"),
    ("resetToTheme", "Reset Colors to Theme"),
    ("resetToThemeHelp", "Candle, moving average and indicator colors you picked go back to the theme's."),
];
/// The ones that are the shared words (words.rs): this table's key, then theirs.
const THEME_SHARED: &[(&str, &str)] = &[
    ("theme", "theme"), ("done", "done"), ("cancel", "cancel"), ("create", "create"), ("name", "name"), ("duplicate", "duplicate"),
];

/// The person's custom themes: themes.json's contents.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CustomThemes {
    pub themes: Vec<CustomTheme>,
}

impl CustomThemes {
    /// themes.json's text (the Swift app's array). Entries that don't read are skipped.
    pub fn parse(text: &str) -> CustomThemes {
        let arr: Vec<Value> = serde_json::from_str(text).unwrap_or_default();
        let themes = arr
            .into_iter()
            .filter_map(|v| serde_json::from_value::<CustomTheme>(v).ok())
            .filter(|t| t.id.starts_with(CUSTOM_PREFIX))
            .map(|mut t| {
                t.normalize();
                t
            })
            .collect();
        CustomThemes { themes }
    }

    /// The file's text, as the Swift app writes it (pretty, sorted keys).
    pub fn to_json(&self) -> String {
        serde_json::to_value(&self.themes).and_then(|v| serde_json::to_string_pretty(&v)).unwrap_or_else(|_| "[]".into())
    }

    /// By id, name or a variant's id (case-insensitive).
    pub fn theme(&self, id: &str) -> Option<&CustomTheme> {
        let k = id.to_lowercase();
        self.themes.iter().find(|t| t.id == k || t.name.to_lowercase() == k || t.light.id == k || t.dark.id == k)
    }

    fn index(&self, id: &str) -> Option<usize> {
        let k = self.theme(id)?.id.clone();
        self.themes.iter().position(|t| t.id == k)
    }

    /// A variant by its id (`custom-xxxx-light` / `-dark`).
    pub fn variant(&self, id: &str) -> Option<&ChartTheme> {
        self.themes.iter().flat_map(|t| [&t.light, &t.dark]).find(|t| t.id == id)
    }

    /// A unique name: "My Theme", "My Theme 2"… (also unlike the built-in families).
    pub fn unique_name(&self, base: &str, except: Option<&str>) -> String {
        let base = if base.trim().is_empty() { "My Theme" } else { base.trim() };
        let taken = |n: &str| {
            let l = n.to_lowercase();
            families().iter().any(|f| f.name.to_lowercase() == l) || self.themes.iter().any(|t| Some(t.id.as_str()) != except && t.name.to_lowercase() == l)
        };
        let mut n = base.to_string();
        let mut k = 2;
        while taken(&n) {
            n = format!("{base} {k}");
            k += 1;
        }
        n
    }

    /// The light and dark variants of a family (built-in or custom) by id or name.
    pub fn family_variants(&self, id: &str) -> Option<(ChartTheme, ChartTheme)> {
        let k = id.to_lowercase();
        if let Some(f) = families().iter().find(|f| f.id == k || f.name.to_lowercase() == k) {
            return Some((named(&f.light).clone(), named(&f.dark).clone()));
        }
        if let Some(t) = builtin().iter().find(|t| t.id == k) {
            return self.family_variants(t.family());
        }
        self.theme(id).map(|t| (t.light.clone(), t.dark.clone()))
    }

    /// A new theme copying a family's two variants (Paper when unknown).
    pub fn create(&mut self, name: &str, from: &str) -> CustomTheme {
        let (light, dark) = self.family_variants(from).unwrap_or_else(|| (named("paper").clone(), named("paper-dark").clone()));
        let base = self.theme(from).map(|t| t.base.clone()).unwrap_or_else(|| families().iter().find(|f| f.id == from.to_lowercase()).map(|f| f.id.clone()).or_else(|| builtin().iter().find(|t| t.id == from).map(|t| t.family().to_string())));
        let mut id;
        loop {
            id = format!("{CUSTOM_PREFIX}{}", crate::watchlist::new_id().replace('-', "")[..8].to_lowercase());
            if self.theme(&id).is_none() {
                break;
            }
        }
        let mut t = CustomTheme { id, name: self.unique_name(name, None), light, dark, base };
        t.normalize();
        self.themes.push(t.clone());
        t
    }

    /// A copy to change: "<name> 2"… of one's own, "<name> Custom" of a built-in family.
    pub fn duplicate(&mut self, id: &str) -> Option<CustomTheme> {
        let name = match self.theme(id) {
            Some(t) => t.name.clone(),
            None => ui_words()["copyName"].as_str()?.replace("{name}", &families().iter().find(|f| f.id == id)?.name),
        };
        Some(self.create(&name, id))
    }

    pub fn rename(&mut self, id: &str, name: &str) -> Option<CustomTheme> {
        let i = self.index(id)?;
        if !name.trim().is_empty() {
            let n = self.unique_name(name, Some(&self.themes[i].id.clone()));
            self.themes[i].name = n;
            self.themes[i].normalize();
        }
        Some(self.themes[i].clone())
    }

    /// Colors by key on one variant: the keys it didn't take.
    pub fn apply_colors(&mut self, id: &str, dark: bool, colors: &serde_json::Map<String, Value>) -> Vec<String> {
        self.index(id).map(|i| self.themes[i].variant_mut(dark).apply_colors(colors)).unwrap_or_default()
    }

    /// The same for an editor: Err with the keys it didn't take.
    pub fn set_colors(&mut self, id: &str, dark: bool, colors: &serde_json::Map<String, Value>) -> Result<CustomTheme, String> {
        let i = self.index(id).ok_or_else(|| "No such theme.".to_string())?;
        let bad = self.apply_colors(id, dark, colors);
        if !bad.is_empty() {
            return Err(format!("Not a color or not a theme color: {}", bad.join(", ")));
        }
        Ok(self.themes[i].clone())
    }

    pub fn set_monospaced(&mut self, id: &str, dark: bool, on: bool) -> Option<CustomTheme> {
        let i = self.index(id)?;
        self.themes[i].variant_mut(dark).monospaced = on;
        Some(self.themes[i].clone())
    }

    /// Every color back to the family it was made from (Paper when not known); name and id stay.
    pub fn reset(&mut self, id: &str) -> Option<CustomTheme> {
        let i = self.index(id)?;
        let base = self.themes[i].base.clone().unwrap_or_else(|| "paper".into());
        let (l, d) = self.family_variants(&base).filter(|_| !base.starts_with(CUSTOM_PREFIX)).unwrap_or_else(|| (named("paper").clone(), named("paper-dark").clone()));
        self.themes[i].light = l;
        self.themes[i].dark = d;
        self.themes[i].normalize();
        Some(self.themes[i].clone())
    }

    pub fn delete(&mut self, id: &str) -> bool {
        match self.index(id) {
            Some(i) => {
                self.themes.remove(i);
                true
            }
            None => false,
        }
    }

    /// One theme as JSON: `{"chartizerTheme":1,"name","light":{colors},"dark":{colors},"monospaced"}`.
    pub fn export(&self, id: &str) -> Option<String> {
        let t = self.theme(id)?;
        let o = serde_json::json!({"chartizerTheme": 1, "name": t.name, "light": t.light.colors(), "dark": t.dark.colors(), "monospaced": t.light.monospaced});
        serde_json::to_string_pretty(&o).ok()
    }

    /// Reads an exported theme into a new one; missing colors come from Paper.
    pub fn import(&mut self, text: &str) -> Result<CustomTheme, String> {
        const BAD: &str = "That file isn't a Chartizer theme (it needs \"light\" and \"dark\" color sets).";
        let o: Value = serde_json::from_str(text).map_err(|_| BAD.to_string())?;
        let (Some(light), Some(dark)) = (o["light"].as_object(), o["dark"].as_object()) else {
            return Err(BAD.into());
        };
        if !light.values().chain(dark.values()).all(Value::is_string) {
            return Err(BAD.into());
        }
        self.create(o["name"].as_str().unwrap_or("Imported theme"), "paper");
        let i = self.themes.len() - 1;
        let th = &mut self.themes[i];
        th.base = None;
        th.light.apply_colors(light);
        th.dark.apply_colors(dark);
        if let Some(m) = o["monospaced"].as_bool() {
            th.light.monospaced = m;
            th.dark.monospaced = m;
        }
        Ok(th.clone())
    }

    /// A sample theme for screenshots: Synthwave's variants with warm candles and a deep plum background.
    pub fn demo(&mut self) -> CustomTheme {
        let t = self.create("Sunset", "synthwave");
        let mut c = serde_json::Map::new();
        for (k, v) in [("background", "#2B1B3D"), ("upBody", "#FFB347"), ("downBody", "#5B2A86"), ("upBorder", "#FFB347"), ("downBorder", "#C77DFF"), ("upWick", "#FFB347"), ("downWick", "#C77DFF"), ("line", "#FFB347"), ("volUp", "#FF8C42"), ("volDown", "#7B2CBF")] {
            c.insert(k.into(), Value::String(v.into()));
        }
        let _ = self.set_colors(&t.id, true, &c);
        c.insert("background".into(), Value::String("#FFF4E6".into()));
        c.insert("downBody".into(), Value::String("#7B2CBF".into()));
        self.set_colors(&t.id, false, &c).unwrap_or(t)
    }
}

/// The custom themes every chart draws from (None until the shell loads themes.json).
static CUSTOM: std::sync::RwLock<Option<CustomThemes>> = std::sync::RwLock::new(None);

/// The loaded custom themes (empty before the shell loads them).
pub fn custom() -> CustomThemes {
    CUSTOM.read().ok().and_then(|g| g.clone()).unwrap_or_default()
}

/// Replaces the custom themes charts draw from.
pub fn set_custom(t: CustomThemes) {
    if let Ok(mut g) = CUSTOM.write() {
        *g = Some(t);
    }
}

/// Whether the shell has loaded themes.json (until then a missing custom theme isn't dropped from the settings).
pub fn custom_loaded() -> bool {
    CUSTOM.read().map(|g| g.is_some()).unwrap_or(false)
}

/// A built-in or custom theme variant by id.
pub fn lookup(id: &str) -> Option<ChartTheme> {
    if let Some(t) = builtin().iter().find(|t| t.id == id) {
        return Some(t.clone());
    }
    CUSTOM.read().ok()?.as_ref()?.variant(id).cloned()
}

/// Families for the pickers, built-in then custom: `{"id","name","light","dark","custom"}` (variants as theme objects).
pub fn all_families_json() -> Vec<Value> {
    let mut out: Vec<Value> = families().iter().map(|f| serde_json::json!({"id": f.id, "name": f.name, "light": f.light, "dark": f.dark, "custom": false})).collect();
    for t in custom().themes {
        out.push(serde_json::json!({"id": t.id, "name": t.name, "light": t.light.id, "dark": t.dark.id, "custom": true}));
    }
    out
}

/// The theme picker: every family with its menu (and what to "ask" before one of yours is deleted), whether it is the one in use ("picked": both variants; "lightPicked" and
/// "darkPicked" for one half), "current" (the chart shows one of its variants: what a new theme starts from) and its
/// spoken name, and the line under the appearance choice.
pub fn picker(light: &str, dark: &str, showing: &str, appearance: &str) -> Value {
    let words = ui_words();
    let word = |k: &str| words[k].as_str().unwrap_or_default();
    let families: Vec<Value> = all_families_json()
        .into_iter()
        .map(|mut f| {
            let (l, d) = (f["light"] == light, f["dark"] == dark);
            f["current"] = (f["light"] == showing || f["dark"] == showing).into();
            // Its menu: a custom theme's own, or a copy of a built-in one to change.
            let item = |id: &str, k: &str| serde_json::json!({"id": id, "label": word(k)});
            f["menu"] = if f["custom"] == true {
                serde_json::json!([item("edit", "editItem"), item("duplicate", "duplicate"), item("export", "export"), {"id": "delete", "label": crate::words::w("delete"), "icon": "trash", "destructive": true}])
            } else {
                serde_json::json!([item("duplicate", "customizeCopy")])
            };
            f["ask"] = custom().themes.iter().find(|t| f["id"] == t.id.as_str()).map(|t| t.ask()).into();
            f["tile"] = word("tile").replace("{name}", f["name"].as_str().unwrap_or_default()).into();
            (f["lightPicked"], f["darkPicked"], f["picked"]) = (l.into(), d.into(), (l && d).into());
            f
        })
        .collect();
    let note = word(match appearance { "light" => "alwaysLight", "dark" => "alwaysDark", _ => "system" });
    serde_json::json!({"families": families, "note": note, "appearances": crate::settings_ui::appearance_choices()})
}

/// The light and dark variants' ids of the family with this id or name, or of the family of the theme with it.
pub fn family_ids(id: &str) -> Option<(String, String)> {
    let c = custom();
    let k = id.to_lowercase();
    let named = all_themes().into_iter().find(|t| t.id == k || t.name.to_lowercase() == k);
    c.family_variants(id).or_else(|| c.family_variants(named?.family())).map(|(l, d)| (l.id, d.id))
}

/// Every theme variant, built-in then custom.
pub fn all_themes() -> Vec<ChartTheme> {
    let mut v = builtin().to_vec();
    for t in custom().themes {
        v.push(t.light);
        v.push(t.dark);
    }
    v
}

/// Changes the loaded custom themes in place (loading an empty set first if none was).
pub fn edit_custom<R>(f: impl FnOnce(&mut CustomThemes) -> R) -> R {
    let mut g = CUSTOM.write().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(CustomThemes::default))
}
