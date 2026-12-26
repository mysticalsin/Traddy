//! Life of a rule card: draft, review, approval, and back to review whenever its content changes.
use crate::text::shorten;
use traddy_domain::*;

const UNSOURCED: &str = "Unsourced engineering rule: no exact citation supports it.";
const FEW_REVIEWS: &str = "Approved with fewer than two agreeing reviewers.";
const DISPUTED: &str = "Approved although a reviewer disagreed.";

/// True when the card quotes a place in an imported document.
pub fn exact_citation(card: &RuleCard) -> bool {
    card.evidence.iter().any(is_exact)
}

pub(crate) fn is_exact(c: &Citation) -> bool {
    c.document_id.as_ref().is_some_and(|d| !d.trim().is_empty()) && !c.locator.trim().is_empty() && !c.quote.trim().is_empty()
}

fn check(card: &RuleCard) -> ApiResult<()> {
    for (value, what) in [(&card.id, "id"), (&card.namespace, "author or namespace"), (&card.title, "title"), (&card.statement, "statement")] {
        if value.trim().is_empty() {
            return Err(ApiError::invalid(format!("The rule card has no {what}.")).hint("Fill it in and save again."));
        }
    }
    let texts = [&card.title, &card.statement, &card.interpretation];
    if texts.iter().any(|t| t.len() > 10_000) || card.evidence.iter().any(|c| c.quote.len() > 2_000) {
        return Err(ApiError::invalid("A text on the rule card is too long.").hint("Keep statements under 10,000 characters and quotes under 2,000."));
    }
    for (i, p) in card.params.iter().enumerate() {
        let sane = [p.value, p.min, p.max, p.step].iter().all(|v| v.is_finite()) && p.min <= p.max && p.step >= 0.0;
        if p.key.trim().is_empty() || !sane {
            return Err(ApiError::invalid(format!("The setting \"{}\" has a value or range that is not usable.", p.label)).hint("Use finite numbers with the minimum below the maximum."));
        }
        if p.value < p.min || p.value > p.max {
            return Err(ApiError::invalid(format!("\"{}\" is {}, outside its range of {} to {}.", p.label, p.value, p.min, p.max)).hint("Change the value or the range."));
        }
        if card.params[..i].iter().any(|q| q.key == p.key) {
            return Err(ApiError::invalid(format!("The setting \"{}\" appears twice.", p.key)).hint("Remove one of them."));
        }
    }
    if card.contradicts.contains(&card.id) {
        return Err(ApiError::invalid("A rule card cannot contradict itself.").hint("Remove its own id from the contradictions."));
    }
    Ok(())
}

/// What a person would call the difference, or nothing when only bookkeeping fields differ.
fn changes(a: &RuleCard, b: &RuleCard) -> Vec<String> {
    let mut out = Vec::new();
    let mut note = |differs: bool, what: &str| {
        if differs {
            out.push(what.to_string());
        }
    };
    note(a.title != b.title, "title");
    note(a.statement != b.statement, "statement");
    note(a.interpretation != b.interpretation, "interpretation");
    note(a.evidence != b.evidence, "evidence");
    note(a.counterexamples != b.counterexamples, "counterexamples");
    note(a.contradicts != b.contradicts, "contradictions");
    note(a.ambiguities != b.ambiguities, "ambiguities");
    note(a.gates_proposals != b.gates_proposals, "whether it gates proposals");
    note(a.tests != b.tests, "tests");
    if a.params != b.params {
        let mut moved = Vec::new();
        for p in &b.params {
            match a.params.iter().find(|q| q.key == p.key) {
                Some(q) if q.value != p.value => moved.push(format!("{} from {} to {}", p.key, q.value, p.value)),
                None => moved.push(format!("{} added", p.key)),
                _ => {}
            }
        }
        moved.extend(a.params.iter().filter(|q| !b.params.iter().any(|p| p.key == q.key)).map(|q| format!("{} removed", q.key)));
        out.push(if moved.is_empty() { "setting details".into() } else { moved.join(", ") });
    }
    out
}

/// Checks a card before saving and records what changed. Editing an approved card sends it back to review.
///
/// Status, reviews, version and history always come from the stored card: an incoming card cannot approve itself.
pub fn save_card(existing: Option<&RuleCard>, incoming: RuleCard, now: Ms) -> ApiResult<RuleCard> {
    check(&incoming)?;
    let mut card = incoming;
    if exact_citation(&card) {
        card.ambiguities.retain(|a| a != UNSOURCED);
    }
    card.updated_at = now;
    let Some(old) = existing else {
        card.status = if card.status == CardStatus::InReview { CardStatus::InReview } else { CardStatus::Draft };
        card.reviews.clear();
        card.version = 1;
        card.history = vec![CardVersion { version: 1, at: now, change: "Created.".into() }];
        return Ok(card);
    };
    if old.id != card.id {
        return Err(ApiError::invalid("The saved card and the edited card have different ids.").hint("Open the card again and repeat the change."));
    }
    if old.namespace != card.namespace {
        return Err(ApiError::refused("A rule cannot move to another author.").hint("Create a new card under the other author instead."));
    }
    if old.status == CardStatus::Superseded {
        return Err(ApiError::refused("This rule card was replaced and can no longer be edited.").hint("Edit the card that replaced it."));
    }
    if old.gates_proposals && !card.gates_proposals {
        return Err(ApiError::refused("This definition is needed before any paper proposal and cannot be made optional.").hint("Review and approve it instead."));
    }
    let wanted = card.status;
    let what = changes(old, &card);
    if what.is_empty() {
        let mut same = old.clone();
        // Moving between draft and review, or retiring a card, is allowed. Approving goes through a decision.
        let open = matches!(old.status, CardStatus::Draft | CardStatus::InReview);
        if wanted != old.status && (wanted == CardStatus::Superseded || (open && matches!(wanted, CardStatus::Draft | CardStatus::InReview))) {
            same.status = wanted;
            same.updated_at = now;
            same.history.push(CardVersion { version: old.version, at: now, change: if wanted == CardStatus::Superseded { "Replaced by another card.".into() } else { "Moved between draft and review.".into() } });
        }
        return Ok(same);
    }
    let mut change = format!("Changed {}.", what.join(", "));
    if old.status == CardStatus::Approved {
        change.push_str(" The earlier approval no longer applies.");
        // These describe the approval that just ended.
        card.ambiguities.retain(|a| a != UNSOURCED && a != FEW_REVIEWS && a != DISPUTED);
    }
    if !old.reviews.is_empty() {
        // Reviews were about the old wording. Their record moves into the history.
        let names: Vec<String> = old.reviews.iter().map(|r| format!("{} ({})", r.reviewer, verdict(r.verdict))).collect();
        change.push_str(&format!(" Reviews of the previous version: {}.", names.join(", ")));
    }
    card.reviews.clear();
    card.version = old.version.saturating_add(1);
    card.history = old.history.clone();
    card.history.push(CardVersion { version: card.version, at: now, change });
    card.status = if old.status == CardStatus::Draft && wanted != CardStatus::InReview { CardStatus::Draft } else { CardStatus::InReview };
    Ok(card)
}

fn verdict(v: ReviewVerdict) -> &'static str {
    match v {
        ReviewVerdict::Agree => "agreed",
        ReviewVerdict::Disagree => "disagreed",
        ReviewVerdict::Unsure => "unsure",
    }
}

fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

fn open_for(card: &RuleCard, id: &str) -> ApiResult<()> {
    if card.id != id {
        return Err(ApiError::invalid("The request names a different rule card.").hint("Open the card again and repeat the step."));
    }
    if card.status == CardStatus::Superseded {
        return Err(ApiError::refused("This rule card was replaced and is closed.").hint("Open the card that replaced it."));
    }
    Ok(())
}

/// Records one opinion per reviewer; a second one from the same person replaces the first.
pub fn review_card(card: &mut RuleCard, params: &CardReviewParams, now: Ms) -> ApiResult<()> {
    open_for(card, &params.id)?;
    let reviewer = params.reviewer.trim();
    if reviewer.is_empty() {
        return Err(ApiError::invalid("The review has no name on it.").hint("Enter the reviewer's name."));
    }
    if params.verdict != ReviewVerdict::Agree && params.note.trim().is_empty() {
        return Err(ApiError::invalid("The review does not say what is wrong.").hint("Add a sentence about the doubt."));
    }
    card.reviews.retain(|r| !same_name(&r.reviewer, reviewer));
    card.reviews.push(CardReview { reviewer: reviewer.into(), at: now, verdict: params.verdict, note: params.note.trim().into() });
    if card.status == CardStatus::Draft {
        card.status = CardStatus::InReview;
    }
    card.updated_at = now;
    Ok(())
}

/// Approval needs a named person's note. Two agreeing reviewers by different names are recommended and the card
/// says when they are absent.
pub fn decide_card(card: &mut RuleCard, params: &CardDecisionParams, by: &str, now: Ms) -> ApiResult<()> {
    open_for(card, &params.id)?;
    let (by, note) = (by.trim(), params.note.trim());
    if by.is_empty() {
        return Err(ApiError::invalid("The decision has no name on it.").hint("Enter who decides."));
    }
    if note.is_empty() {
        return Err(ApiError::invalid("The decision gives no reason.").hint("Write one sentence about why, so it can be checked later."));
    }
    let to = if params.approve { CardStatus::Approved } else { CardStatus::Rejected };
    if card.status == to {
        return Err(ApiError::refused(format!("This rule card is already {}.", if params.approve { "approved" } else { "rejected" })).hint("Edit it to start a new review."));
    }
    let mut change = format!("{} by {by}: {}", if params.approve { "Approved" } else { "Rejected" }, shorten(note, 1_000));
    card.ambiguities.retain(|a| a != UNSOURCED && a != FEW_REVIEWS && a != DISPUTED);
    if params.approve {
        check(card)?;
        // Reviews are one per name, so this counts different people.
        let agree = card.reviews.iter().filter(|r| r.verdict == ReviewVerdict::Agree).count();
        let marks = [
            (!exact_citation(card), UNSOURCED),
            (agree < 2, FEW_REVIEWS),
            (card.reviews.iter().any(|r| r.verdict == ReviewVerdict::Disagree), DISPUTED),
        ];
        for (_, text) in marks.iter().filter(|m| m.0) {
            card.ambiguities.push(text.to_string());
            change.push_str(&format!(" ({text})"));
        }
    }
    card.status = to;
    card.updated_at = now;
    card.history.push(CardVersion { version: card.version, at: now, change });
    Ok(())
}

/// Makes every contradiction visible from both cards. Returns how many entries were added. Versions stay the same:
/// what a rule says does not change because another card disagrees with it.
pub fn mirror_contradictions(cards: &mut [RuleCard]) -> u32 {
    let pairs: Vec<(String, String)> = cards.iter().flat_map(|c| c.contradicts.iter().map(|o| (o.clone(), c.id.clone()))).collect();
    let mut added = 0;
    for (to, from) in pairs {
        if let Some(c) = cards.iter_mut().find(|c| c.id == to && to != from && !c.contradicts.contains(&from)) {
            c.contradicts.push(from);
            added += 1;
        }
    }
    added
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn card(id: &str) -> RuleCard {
        RuleCard {
            id: id.into(),
            namespace: "Harbour School".into(),
            title: format!("Rule {id}"),
            statement: "A body closes beyond the shelf.".into(),
            interpretation: String::new(),
            params: vec![CardParam { key: "bars".into(), label: "Bars".into(), value: 2.0, min: 1.0, max: 5.0, step: 1.0, unit: "bars".into(), hypothesis: true }],
            evidence: vec![],
            counterexamples: vec![],
            contradicts: vec![],
            ambiguities: vec![],
            status: CardStatus::Draft,
            reviews: vec![],
            version: 1,
            history: vec![],
            gates_proposals: true,
            tests: vec![],
            updated_at: 0,
        }
    }

    pub fn cite(doc: &str, quote: &str) -> Citation {
        Citation { document_id: Some(doc.into()), passage_id: None, locator: "Entry".into(), quote: quote.into() }
    }

    fn approve(c: &mut RuleCard) -> ApiResult<()> {
        decide_card(c, &CardDecisionParams { id: c.id.clone(), approve: true, note: "Matches the examples".into() }, "Robin", 20)
    }

    fn agree(c: &mut RuleCard, who: &str) {
        review_card(c, &CardReviewParams { id: c.id.clone(), reviewer: who.into(), verdict: ReviewVerdict::Agree, note: String::new() }, 10).unwrap();
    }

    #[test]
    fn a_card_cannot_arrive_approved_or_with_reviews() {
        let mut c = card("a");
        c.status = CardStatus::Approved;
        c.version = 9;
        c.reviews.push(CardReview { reviewer: "x".into(), at: 0, verdict: ReviewVerdict::Agree, note: String::new() });
        let s = save_card(None, c.clone(), 1).unwrap();
        assert_eq!((s.status, s.version, s.reviews.len()), (CardStatus::Draft, 1, 0));
        // Nor can a stored draft be approved by saving it.
        c.statement = s.statement.clone();
        assert_eq!(save_card(Some(&s), c, 2).unwrap().status, CardStatus::Draft);
    }

    #[test]
    fn editing_an_approved_card_reopens_it_with_a_new_version() {
        let mut c = save_card(None, card("a"), 1).unwrap();
        agree(&mut c, "Ana");
        approve(&mut c).unwrap();
        assert_eq!(c.status, CardStatus::Approved);
        let mut e = c.clone();
        e.params[0].value = 3.0;
        let e = save_card(Some(&c), e, 30).unwrap();
        assert_eq!((e.status, e.version, e.reviews.len()), (CardStatus::InReview, 2, 0));
        let last = &e.history.last().unwrap().change;
        assert!(last.contains("bars from 2 to 3") && last.contains("Ana"), "{last}");
        assert!(!e.ambiguities.iter().any(|a| a == UNSOURCED));
        // Saving without a change keeps the approval.
        assert_eq!(save_card(Some(&c), c.clone(), 31).unwrap(), c);
    }

    #[test]
    fn approval_records_who_and_why_and_what_is_weak() {
        let mut c = save_card(None, card("a"), 1).unwrap();
        for (by, note) in [("", "why"), ("Robin", "  ")] {
            assert!(decide_card(&mut c, &CardDecisionParams { id: "a".into(), approve: true, note: note.into() }, by, 2).is_err());
        }
        agree(&mut c, "Ana");
        agree(&mut c, " ana ");
        approve(&mut c).unwrap();
        assert!(c.history.last().unwrap().change.starts_with("Approved by Robin: Matches the examples"));
        assert!(c.ambiguities.iter().any(|a| a == UNSOURCED) && c.ambiguities.iter().any(|a| a == FEW_REVIEWS), "one person twice is one reviewer");
        assert!(approve(&mut c).is_err());

        let mut d = card("b");
        d.evidence.push(cite("doc", "closes beyond"));
        let mut d = save_card(None, d, 1).unwrap();
        agree(&mut d, "Ana");
        agree(&mut d, "Ben");
        approve(&mut d).unwrap();
        assert!(d.ambiguities.is_empty(), "{:?}", d.ambiguities);
    }

    #[test]
    fn bad_values_and_forbidden_edits_are_refused() {
        let ok = card("a");
        let bad: [fn(&mut RuleCard); 6] = [
            |c| c.params[0].value = f64::NAN,
            |c| c.params[0].value = 6.0,
            |c| c.params.push(c.params[0].clone()),
            |c| c.statement = " ".into(),
            |c| c.contradicts.push("a".into()),
            |c| c.id.clear(),
        ];
        for f in bad {
            let mut c = ok.clone();
            f(&mut c);
            assert!(save_card(None, c, 0).unwrap_err().hint.is_some());
        }
        let edits: [fn(&mut RuleCard); 3] = [|c| c.namespace = "Other".into(), |c| c.gates_proposals = false, |c| c.id = "z".into()];
        for f in edits {
            let mut c = ok.clone();
            f(&mut c);
            assert!(save_card(Some(&ok), c, 0).is_err());
        }
        let mut c = ok.clone();
        assert!(review_card(&mut c, &CardReviewParams { id: "a".into(), reviewer: "A".into(), verdict: ReviewVerdict::Disagree, note: "".into() }, 0).is_err());
    }

    #[test]
    fn contradictions_show_on_both_cards_once() {
        let mut cards = [card("a"), card("b")];
        cards[0].contradicts.push("b".into());
        assert_eq!(mirror_contradictions(&mut cards), 1);
        assert_eq!(cards[1].contradicts, ["a"]);
        assert_eq!(mirror_contradictions(&mut cards), 0);
    }
}
