//! Chart columns from the bars known at a clock.
use crate::resample::{merge, period_end};
use traddy_domain::*;

/// Chart columns from known bars. Resamples `bars` (of `base`) to `tf`; the last bar is marked as forming when
/// its period has not ended at `clock`. Nothing later than `clock` can come out.
///
/// `after` keeps bars opening at or after it, `before` those opening before it, and of what is left the newest
/// `limit` come out.
#[allow(clippy::too_many_arguments)]
pub fn columns(
    bars: &[Bar],
    base: Tf,
    tf: Tf,
    clock: Ms,
    instrument: &Instrument,
    provenance: Provenance,
    after: Option<Ms>,
    before: Option<Ms>,
    limit: usize,
) -> ApiResult<BarsCol> {
    if tf < base {
        return Err(ApiError::invalid(format!("This data has {} bars, so {} bars cannot be shown.", base.label(), tf.label()))
            .hint(format!("Choose {} or longer.", base.label())));
    }
    // A bar is known at its close. This is the only place the future is cut off, and it comes first.
    let known = &bars[..bars.partition_point(|b| b.t.saturating_add(base.ms()) <= clock)];
    let open_of = |b: &Bar| if tf == base { b.t } else { tf.open_of(b.t) };
    let first = after.map_or(0, |a| known.partition_point(|b| open_of(b) < a));
    let mut end = before.map_or(known.len(), |x| known.partition_point(|b| open_of(b) < x));

    // Walk back period by period, so a chart of the last few hundred bars does not touch years of data.
    let mut out: Vec<Bar> = Vec::with_capacity(limit.min(4096));
    while end > first && out.len() < limit {
        let t = open_of(&known[end - 1]);
        let mut start = end - 1;
        while start > first && known[start - 1].t >= t {
            start -= 1;
        }
        let mut b = Bar { t, ..known[start] };
        known[start + 1..end].iter().for_each(|x| merge(&mut b, x));
        out.push(b);
        end = start;
    }
    out.reverse();

    let price = |f: fn(&Bar) -> i64| out.iter().map(|b| instrument.to_price(f(b))).collect::<Vec<f64>>();
    Ok(BarsCol {
        instrument_id: instrument.id.clone(),
        tf,
        o: price(|b| b.o),
        h: price(|b| b.h),
        l: price(|b| b.l),
        c: price(|b| b.c),
        v: out.iter().map(|b| b.v as f64).collect(),
        // `end` stopped at the first base bar used, so anything before it is older.
        has_more: end > 0,
        last_is_forming: tf != base && out.last().is_some_and(|b| period_end(tf, b.t) > clock),
        t: out.iter().map(|b| b.t).collect(),
        provenance,
    })
}

