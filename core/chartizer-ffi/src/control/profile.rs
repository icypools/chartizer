//! get_volume_profile: a volume profile on the chart, built from the bars the chart has (its finer ones when loaded).

use super::*;
use chartizer_core::{volume_profile as vp, Bar};

/// A date given as ISO 8601 (with a zone) or as yyyy-MM-dd (midnight in the chart's zone).
fn date(s: &str, tz: chrono_tz::Tz) -> Option<f64> {
    let s = s.trim();
    let plain = s.len() == 10 && s.as_bytes().get(4) == Some(&b'-');
    if !plain && !s.contains('T') {
        return None;
    }
    let t = parse_time(&json!(s))?;
    if !plain {
        return Some(t);
    }
    let off = chartizer_core::timezones::seconds_from_gmt(tz, t) as f64;
    let first = t - off;
    Some(t - chartizer_core::timezones::seconds_from_gmt(tz, first) as f64)
}

pub(super) fn get(ctx: &mut Ctx, a: &Args) -> R {
    let s = ctx.s()?;
    let id = find_study(s, &a.need("id")?)?;
    let r = s.studies.iter().find(|x| x.id == id).ok_or_else(|| format!("No indicator {id} on the chart"))?;
    let kind = r.study.kind;
    if !matches!(kind, StudyKind::VpFixed | StudyKind::VpVisible) {
        return Err(format!("{} is not a volume profile", kind.name()));
    }
    let bars = &s.chart.bars;
    if bars.is_empty() {
        return Err("No bars on the chart yet".into());
    }
    let (rows, va) = ((r.study.p(0).round() as i64).max(1), r.study.p(1));
    let src = s.profile_source(r);
    let fine: Option<&Vec<Bar>> = src.and_then(|iv| s.fine_bars.get(&iv));
    let profiles: Vec<vp::Profile> = if kind == StudyKind::VpFixed {
        let mut ps = vp::fixed(bars, fine.map(|v| &v[..]), s.interval, r.profile_period(s.interval), rows, va, s.utc_sessions());
        let n = a.f64("count").map(|c| c.max(1.0) as usize).unwrap_or(1);
        ps.split_off(ps.len().saturating_sub(n))
    } else {
        let from = a.str("from").and_then(|d| date(&d, s.chart.tz)).unwrap_or(bars[bars.len().saturating_sub(150)].time);
        let to = a.str("to").and_then(|d| date(&d, s.chart.tz));
        let src_bars = fine.filter(|f| f.first().is_some_and(|b| b.time <= from)).unwrap_or(bars);
        vp::build(src_bars, rows, va, Some(from), to).into_iter().collect()
    };
    let iv = s.interval.name();
    let source = match src {
        Some(x) if fine.is_none() => format!("chart bars ({} not available)", x.name()),
        Some(x) => format!("{} bars", x.name()),
        None => format!("chart bars ({iv})"),
    };
    let with_rows = a.bool("rows") != Some(false);
    let ps: Vec<Value> = profiles
        .iter()
        .map(|p| {
            let mut d = json!({"start": iso(p.start), "end": iso(p.end), "poc": p.poc_price(), "value_area_high": p.vah(), "value_area_low": p.val(),
                "total_volume": p.total()});
            if with_rows {
                d["rows"] = json!(p
                    .rows
                    .iter()
                    .enumerate()
                    .map(|(k, r)| json!({"low": p.price(k as f64), "high": p.price(k as f64 + 1.0), "up": r.up, "down": r.down}))
                    .collect::<Vec<_>>());
            }
            d
        })
        .collect();
    Ok(json!({"source": source, "profiles": ps}))
}
