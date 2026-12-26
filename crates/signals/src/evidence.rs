//! The evidence matrix: six independent questions, each answered once however many signals agree inside it.
use crate::config::{RULE_INDICATION, RULE_NEWS};
use crate::levels::REACTION_WINDOW;
use crate::text::{beyond, side_word, tf_word};
use crate::{SignalEngine, StateContext};
use traddy_domain::*;

/// Independent groups that have to support a candidate.
const MIN_SUPPORT: u32 = 3;

struct Row {
    verdict: EvidenceVerdict,
    strength: f64,
    summary: String,
    details: Vec<String>,
    merged: Vec<String>,
    veto: Vec<String>,
    contrary: Vec<String>,
    rule_ids: Vec<String>,
}

impl Row {
    fn new(verdict: EvidenceVerdict, strength: f64, summary: impl Into<String>) -> Self {
        let strength = if strength.is_finite() { strength.clamp(0.0, 1.0) } else { 0.0 };
        Self { verdict, strength, summary: summary.into(), details: vec![], merged: vec![], veto: vec![], contrary: vec![], rule_ids: vec![] }
    }
}

impl SignalEngine {
    /// All six evidence groups, for a direction or for the wave's own direction.
    pub fn evidence(&self, direction: Option<Direction>, ctx: &StateContext) -> EvidenceMatrix {
        let dir = direction.or(self.wave().direction);
        let feed = self.feed(ctx);
        let rows = [
            (EvidenceGroup::Structure, self.structure_row(dir)),
            (EvidenceGroup::LevelReaction, self.level_row(dir)),
            (EvidenceGroup::Wave, self.wave_row(dir)),
            (EvidenceGroup::SessionLiquidity, self.session_row()),
            (EvidenceGroup::NewsRegime, self.news_row(ctx)),
            (EvidenceGroup::DataQuality, self.data_row(&feed)),
        ];
        let count = |v: EvidenceVerdict| rows.iter().filter(|(_, r)| r.verdict == v).count() as u32;
        let (supports, opposes, missing) = (count(EvidenceVerdict::Supports), count(EvidenceVerdict::Opposes), count(EvidenceVerdict::Missing));
        let score = rows
            .iter()
            .map(|(_, r)| match r.verdict {
                EvidenceVerdict::Supports => r.strength,
                EvidenceVerdict::Opposes => -r.strength,
                _ => 0.0,
            })
            .sum();
        let mut vetoes: Vec<String> = rows.iter().flat_map(|(_, r)| r.veto.iter().cloned()).collect();
        let state = self.wave().state;
        let same_way = dir.is_some() && dir == self.wave().direction;
        let confirmed = same_way && matches!(state, WaveState::WaveConfirmed | WaveState::PaperProposal);
        if confirmed && !self.wave().unapproved_rules.is_empty() {
            vetoes.push(format!("These rule cards are not approved: {}.", self.wave().unapproved_rules.join(", ")));
        }
        let fresh = feed.status == FeedStatus::Fresh;
        let outcome = if !ctx.blockers.is_empty() {
            DecisionWord::Blocked
        } else if state == WaveState::WaveConfirmed && confirmed && vetoes.is_empty() && supports >= MIN_SUPPORT {
            DecisionWord::Candidate
        } else if same_way && self.in_wave() && fresh {
            DecisionWord::Watch
        } else {
            DecisionWord::Wait
        };
        let contrary = self.contrary(dir, ctx, &rows);
        let items = rows
            .into_iter()
            .map(|(group, r)| EvidenceItem {
                group,
                verdict: r.verdict,
                strength: r.strength,
                summary: r.summary,
                details: r.details,
                rule_ids: r.rule_ids,
                observed_at: self.clock(),
                mandatory: matches!(group, EvidenceGroup::Wave | EvidenceGroup::DataQuality),
                merged: r.merged,
            })
            .collect();
        EvidenceMatrix { at: self.clock(), direction: dir, items, score, supports, opposes, missing, vetoes, contrary, outcome }
    }

    /// From a confirmed indication until the wave ends.
    pub(crate) fn in_wave(&self) -> bool {
        use WaveState::*;
        matches!(self.wave().state, IndicationConfirmed | CorrectionPending | CorrectionObserved | ContinuationPending | WaveConfirmed | PaperProposal)
    }

    fn structure_row(&self, dir: Option<Direction>) -> Row {
        let frames = [self.structure(Tf::H1), self.structure(Tf::H4)];
        let trend_sign = |t: Trend| match t {
            Trend::Up => 1,
            Trend::Down => -1,
            _ => 0,
        };
        let word = |t: Trend| match t {
            Trend::Up => "rising",
            Trend::Down => "falling",
            Trend::Range => "ranging",
            Trend::Unknown => "unknown",
        };
        let summary = format!("1-hour structure is {}, 4-hour structure is {}.", word(frames[0].trend), word(frames[1].trend));
        let known = frames.iter().filter(|f| f.trend != Trend::Unknown).count();
        let mut row = match dir {
            _ if known == 0 => Row::new(EvidenceVerdict::Missing, 0.0, "Not enough 1-hour and 4-hour swings to read the larger structure."),
            None => Row::new(EvidenceVerdict::Neutral, 0.0, summary),
            Some(d) => {
                let s: Vec<i64> = frames.iter().map(|f| trend_sign(f.trend) * d.sign()).collect();
                let (with, against) = (s.iter().filter(|x| **x > 0).count(), s.iter().filter(|x| **x < 0).count());
                match (with, against) {
                    (w, 0) if w > 0 => Row::new(EvidenceVerdict::Supports, w as f64 / 2.0, summary),
                    (0, a) if a > 0 => {
                        let mut r = Row::new(EvidenceVerdict::Opposes, a as f64 / 2.0, summary);
                        r.contrary.push(format!("Larger structure points against a {} trade.", side_word(d)));
                        if a == 2 {
                            r.veto.push(format!("The 1-hour and 4-hour structure both point against a {} trade.", side_word(d)));
                        }
                        r
                    }
                    (1, 1) => {
                        let mut r = Row::new(EvidenceVerdict::Neutral, 0.0, summary);
                        r.contrary.push("The 1-hour and 4-hour structure disagree with each other.".into());
                        r
                    }
                    _ => Row::new(EvidenceVerdict::Neutral, 0.0, summary),
                }
            }
        };
        for f in &frames {
            if f.trend != Trend::Unknown {
                row.merged.push(format!("{} swings", tf_word(f.tf)));
            }
            if let (Some(a), Some(b)) = (f.ema_fast, f.ema_slow) {
                let side = if a >= b { "above" } else { "below" };
                row.details.push(format!("{}: the 20-bar average is {side} the 50-bar average.", f.tf.label()));
                row.merged.push(format!("{} averages", tf_word(f.tf)));
            }
            if let Some(e) = f.efficiency {
                row.details.push(format!("{}: {:.0}% of the movement over 20 bars was net progress.", f.tf.label(), e * 100.0));
            }
        }
        row
    }

    fn level_row(&self, dir: Option<Direction>) -> Row {
        if self.levels().is_empty() {
            return Row::new(EvidenceVerdict::Missing, 0.0, "No price levels are known yet.");
        }
        let since = self.clock() - REACTION_WINDOW;
        let since = if self.wave().direction == dir { self.wave.origin_t().map_or(since, |o| since.max(o)) } else { since };
        let mut recent: Vec<_> = self.book.reactions().iter().filter(|r| r.at > since).collect();
        recent.sort_by(|a, b| b.strength.total_cmp(&a.strength).then(b.at.cmp(&a.at)));
        let Some(d) = dir else {
            let text = if recent.is_empty() { "No recent reaction at a level.".into() } else { format!("{} levels reacted recently. No direction to judge them for.", recent.len()) };
            return Row::new(EvidenceVerdict::Neutral, 0.0, text);
        };
        let say = |r: &crate::levels::Reaction| {
            let what = match r.kind {
                TouchKind::Rejection => "was rejected",
                TouchKind::Break => "was broken",
                TouchKind::Acceptance => "was broken and accepted",
                TouchKind::Retest => "held on a retest",
                TouchKind::Approach | TouchKind::WickOnly => "was touched",
            };
            format!("{} {what} at {} UTC.", r.label, iso_minute(r.at))
        };
        let (with, against): (Vec<_>, Vec<_>) = recent.iter().partition(|r| r.favours == d.sign());
        let best = |v: &[&crate::levels::Reaction]| v.first().map_or(0.0, |r| r.strength);
        let (w, a) = (best(&with), best(&against));
        let mut row = match (with.first(), against.first()) {
            (Some(r), _) if w > a => Row::new(EvidenceVerdict::Supports, w, say(r)),
            (_, Some(r)) if a > w => Row::new(EvidenceVerdict::Opposes, a, say(r)),
            (None, None) => Row::new(EvidenceVerdict::Neutral, 0.0, "No recent reaction at a level."),
            _ => Row::new(EvidenceVerdict::Neutral, 0.0, "Reactions at levels point both ways."),
        };
        if let Some(r) = against.first() {
            row.contrary.push(format!("Against the trade: {}", say(r)));
        }
        row.details = recent.iter().take(6).map(|r| say(r)).collect();
        row.merged = recent.iter().map(|r| r.label.clone()).collect();
        row
    }

    fn wave_row(&self, dir: Option<Direction>) -> Row {
        use WaveState::*;
        let w = self.wave();
        let mut row = match w.state {
            Unknown => {
                let mut r = Row::new(EvidenceVerdict::Missing, 0.0, "The wave engine does not have enough history.");
                r.veto.push("There is not enough history to judge waves.".into());
                r
            }
            Abstain => {
                let why = w.abstain_reasons.first().map_or("The evidence is contradictory.", String::as_str);
                let mut r = Row::new(EvidenceVerdict::Missing, 0.0, format!("Standing aside. {why}"));
                r.veto.push(format!("The wave engine is standing aside. {why}"));
                r
            }
            RangeOrNoise | IndicationCandidate => Row::new(EvidenceVerdict::Neutral, 0.0, "There is no wave."),
            _ if dir.is_some() && dir != w.direction => {
                let mut r = Row::new(EvidenceVerdict::Opposes, 0.8, "The wave being tracked runs the other way.");
                r.contrary.push("The wave being tracked runs the other way.".into());
                r
            }
            WaveConfirmed | PaperProposal => Row::new(EvidenceVerdict::Supports, 1.0, format!("A {} wave is confirmed.", w.direction.map_or("", side_word))),
            _ => Row::new(EvidenceVerdict::Neutral, 0.0, format!("A {} wave is forming and not confirmed.", w.direction.map_or("", side_word))),
        };
        row.details.push(w.next.clone());
        row.rule_ids = w.transitions.iter().map(|t| t.rule_id.clone()).fold(Vec::new(), |mut v, id| {
            if !v.contains(&id) {
                v.push(id);
            }
            v
        });
        if row.rule_ids.is_empty() {
            row.rule_ids.push(RULE_INDICATION.into());
        }
        if self.in_wave() {
            row.merged = row.rule_ids.clone();
        }
        row
    }

    fn session_row(&self) -> Row {
        let Some(last) = self.last_bar() else {
            return Row::new(EvidenceVerdict::Missing, 0.0, "No bars yet.");
        };
        let session = session_at(last.t);
        let liq = self.liquidity();
        let (name, busy) = match session {
            SessionName::LondonNewYork => ("London and New York overlap", 1.0),
            SessionName::London => ("London session", 0.8),
            SessionName::NewYork => ("New York session", 0.8),
            SessionName::Asia => ("Asian session", 0.4),
            SessionName::OffHours => ("Between the main sessions", 0.0),
            SessionName::Closed => ("Market closed", 0.0),
        };
        let ratio = liq.spread_ratio;
        let summary = format!("{name}. {}", liq.label);
        let mut row = match ratio {
            Some(r) if r > 2.0 => {
                let mut x = Row::new(EvidenceVerdict::Opposes, 0.8, summary);
                x.contrary.push(format!("The spread is {r:.1} times its usual size."));
                x
            }
            _ if busy == 0.0 => {
                let mut x = Row::new(EvidenceVerdict::Opposes, 0.5, summary);
                x.contrary.push(format!("{name}: few participants, moves are easily reversed."));
                x
            }
            Some(r) if r > 1.5 => Row::new(EvidenceVerdict::Neutral, 0.0, summary),
            _ if busy < 0.5 => Row::new(EvidenceVerdict::Neutral, 0.0, summary),
            // An unknown spread is weaker support than a normal one.
            r => Row::new(EvidenceVerdict::Supports, if r.is_some() { busy } else { busy * 0.6 }, summary),
        };
        row.merged.push("session".into());
        match ratio {
            Some(_) => row.merged.push("spread".into()),
            None => row.details.push("The data has no spread, so trading cost is unknown.".into()),
        }
        if let Some(v) = liq.volume_ratio {
            row.merged.push("volume".into());
            row.details.push(format!("Volume is {v:.1} times the average for this time of day."));
        }
        row
    }

    fn news_row(&self, ctx: &StateContext) -> Row {
        let vol = self.volatility();
        let regime = match vol.regime {
            VolRegime::Quiet => "quiet",
            VolRegime::Normal => "normal",
            VolRegime::Elevated => "elevated",
            VolRegime::Extreme => "extreme",
            VolRegime::Unknown => "not known yet",
        };
        let mut row = if ctx.news.blackout {
            let mut r = Row::new(EvidenceVerdict::Opposes, 1.0, "A high-impact release is too close.");
            r.veto.push(format!("News window: {}", ctx.news.note));
            r.contrary.push(format!("News window: {}", ctx.news.note));
            r
        } else if !ctx.news.calendar_covers {
            let mut r = Row::new(EvidenceVerdict::Missing, 0.0, "No calendar covers this time, so upcoming news is unknown.");
            r.contrary.push("Upcoming news is unknown because no calendar covers this time.".into());
            r
        } else {
            match vol.regime {
                VolRegime::Extreme => {
                    let mut r = Row::new(EvidenceVerdict::Opposes, 0.8, "No release is close, but volatility is extreme.");
                    r.contrary.push("Volatility is extreme: stops are hit by noise and fills are worse.".into());
                    r
                }
                VolRegime::Normal => Row::new(EvidenceVerdict::Supports, 0.7, "No high-impact release is close and volatility is normal."),
                VolRegime::Elevated => Row::new(EvidenceVerdict::Supports, 0.4, "No high-impact release is close. Volatility is elevated."),
                VolRegime::Quiet => Row::new(EvidenceVerdict::Neutral, 0.0, "No high-impact release is close. Volatility is low, so breaks often fade."),
                VolRegime::Unknown => Row::new(EvidenceVerdict::Neutral, 0.0, "No high-impact release is close. Volatility cannot be ranked yet."),
            }
        };
        row.details.push(ctx.news.note.clone());
        row.details.push(match vol.rank_pct {
            Some(r) => format!("Volatility is {regime}: rank {r:.0} of 100 against the last 20 trading days."),
            None => "Volatility needs at least five finished trading days to be ranked.".into(),
        });
        row.merged = vec!["news window".into(), "calendar coverage".into(), "volatility".into()];
        row.rule_ids.push(RULE_NEWS.into());
        row
    }

    fn data_row(&self, feed: &FeedQuality) -> Row {
        let mut row = match feed.status {
            FeedStatus::Fresh => Row::new(EvidenceVerdict::Supports, 1.0, feed.note.clone()),
            FeedStatus::Unknown => Row::new(EvidenceVerdict::Missing, 0.0, feed.note.clone()),
            FeedStatus::Stale | FeedStatus::Gap => Row::new(EvidenceVerdict::Opposes, 1.0, feed.note.clone()),
        };
        if feed.status != FeedStatus::Fresh {
            row.veto.push(feed.note.clone());
            row.contrary.push(feed.note.clone());
        }
        row.merged = vec!["data age".into(), "missing bars".into()];
        row
    }

    /// The best arguments against, strongest first. Never empty: a picture without doubts is not a true one.
    fn contrary(&self, dir: Option<Direction>, ctx: &StateContext, rows: &[(EvidenceGroup, Row)]) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut order: Vec<&Row> = rows.iter().map(|(_, r)| r).collect();
        order.sort_by(|a, b| (b.verdict == EvidenceVerdict::Opposes, b.strength).partial_cmp(&(a.verdict == EvidenceVerdict::Opposes, a.strength)).unwrap_or(std::cmp::Ordering::Equal));
        for r in order {
            out.extend(r.contrary.iter().cloned());
        }
        if let (Some(d), Some(price), Some(atr)) = (dir, self.last_price(), self.atr(self.cfg.structure_tf)) {
            let ahead = |l: &&Level| (l.price - price) * d.sign() as f64 > 0.0 && (l.price - price).abs() <= atr;
            if let Some(l) = self.levels().iter().filter(ahead).min_by(|a, b| (a.price - price).abs().total_cmp(&(b.price - price).abs())) {
                out.push(format!("{} at {} is less than one average 15-minute range {} price.", l.label, crate::text::price_f(&self.inst, l.price), beyond(d)));
            }
        }
        if let Some(f) = self.wave().leg.as_ref().and_then(|l| l.retrace_frac).filter(|f| *f > 0.7) {
            out.push(format!("The correction gave back {:.0}% of the leg, which is close to failing.", f * 100.0));
        }
        if self.wave().state == WaveState::RangeOrNoise {
            out.push("There is no wave. Trades inside a range have no edge by these rules.".into());
        }
        if ctx.provenance == Provenance::Synthetic {
            out.push("This is generated data and says nothing about a real market.".into());
        }
        out.push("The numbers in the rules are hypotheses that have not been proven on this market.".into());
        out
    }
}
