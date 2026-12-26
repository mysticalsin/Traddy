use crate::params::*;
use crate::{App, Ctx};
use traddy_domain::*;
use traddy_risk::policy as rules;

/// `accounts.policies`: Firm rules on file.
pub fn policies(app: &mut App, _ctx: &Ctx, _p: Empty) -> ApiResult<Vec<FirmPolicy>> {
    let mut all: Vec<FirmPolicy> = app.all("policies")?;
    all.sort_by(|a, b| (a.firm.to_lowercase(), &a.program, &a.stage, &a.id).cmp(&(b.firm.to_lowercase(), &b.program, &b.stage, &b.id)));
    Ok(all)
}

fn check_policy(p: &FirmPolicy) -> ApiResult<()> {
    let bad = |what: &str| Err(ApiError::invalid(format!("{what} is not usable.")).hint("Leave a limit empty when the firm's page does not state it."));
    if p.firm.trim().is_empty() {
        return Err(ApiError::invalid("The rules have no firm name.").hint("Enter the firm these rules belong to."));
    }
    let texts = [&p.firm, &p.program, &p.stage, &p.terminal, &p.policy_url];
    if texts.iter().any(|t| t.chars().count() > 300) || p.notes.len() > 20_000 || p.restrictions.len() > 100 || p.restrictions.iter().any(|r| r.len() > 2_000) {
        return Err(ApiError::invalid("A text in the rules is too long.").hint("Shorten it. The link leads to the full page."));
    }
    let url = p.policy_url.trim();
    if !(url.is_empty() || url.starts_with("https://") || url.starts_with("http://")) {
        return bad("The link to the firm's page");
    }
    let amounts = [
        (p.account_size_micros, "The account size"),
        (p.max_loss_micros, "The total loss limit"),
        (p.profit_target_micros, "The profit target"),
    ];
    for (v, what) in amounts {
        if v.is_some_and(|v| v <= 0) {
            return bad(what);
        }
    }
    // Here 0 is an answer: the firm has no such rule.
    if p.daily_loss_micros.is_some_and(|v| v < 0) {
        return bad("The daily loss limit");
    }
    if p.consistency_pct.is_some_and(|v| !(v > 0.0 && v <= 100.0)) {
        return bad("The consistency rule");
    }
    if p.max_qty.is_some_and(|v| !(v.is_finite() && v >= 0.0)) {
        return bad("The largest size");
    }
    if p.reset_min >= 1440 {
        return bad("The daily reset time");
    }
    if p.stale_after_days == 0 || p.stale_after_days > 366 {
        return Err(ApiError::invalid("The number of days until the check is out of date must be between 1 and 366."));
    }
    if p.news_window_min.is_some_and(|v| v > 1440) {
        return bad("The news window");
    }
    Ok(())
}

/// The rules without who checked them, their version and the save time: what a signature is about.
fn content(p: &FirmPolicy) -> FirmPolicy {
    FirmPolicy { verified_at: None, verified_by: None, updated_at: 0, version: None, ..p.clone() }
}

fn title(p: &FirmPolicy) -> String {
    [&p.firm, &p.program, &p.stage].iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ")
}

/// The rules as the log keeps them, so that versions can be compared. Without the name of who signed.
fn on_record(p: &FirmPolicy) -> Option<String> {
    serde_json::to_string(&FirmPolicy { verified_by: None, ..p.clone() }).ok()
}

/// `accounts.save_policy`: Saves firm rules. Any change needs a new signature.
pub fn save_policy(app: &mut App, ctx: &Ctx, mut p: FirmPolicy) -> ApiResult<FirmPolicy> {
    check_policy(&p)?;
    for t in [&mut p.firm, &mut p.program, &mut p.stage, &mut p.terminal, &mut p.policy_url] {
        *t = t.trim().to_string();
    }
    // A signature comes from `sign_policy` only, whatever the request says.
    p.verified_at = None;
    p.verified_by = None;
    p.updated_at = ctx.now;
    let old = if p.id.is_empty() { None } else { Some(app.need::<FirmPolicy>("policies", "set of firm rules", &p.id)?) };
    let signature_lost = old.as_ref().is_some_and(|o| o.verified_at.is_some());
    match &old {
        Some(o) if content(o) == content(&p) => return Ok(o.clone()),
        Some(o) => p.version = Some(o.version.unwrap_or(1).saturating_add(1)),
        None => {
            p.id = app.new_id("policy")?;
            p.version = Some(1);
        }
    }
    app.save("policies", &p.id, &p)?;
    let version = p.version.unwrap_or(1);
    let end = if signature_lost { " The earlier signature no longer counts." } else { "" };
    app.audit(ctx, "policy", &p.id, format!("Saved version {version} of the rules for {}.{end}", title(&p)), on_record(&p))?;
    Ok(p)
}

/// `accounts.sign_policy`: Confirms the rules match the firm's page.
pub fn sign_policy(app: &mut App, ctx: &Ctx, p: SignPolicyParams) -> ApiResult<FirmPolicy> {
    let name = p.name.trim();
    if name.is_empty() || name.chars().count() > 80 {
        return Err(ApiError::invalid("The signature needs a name of at most 80 characters.").hint("Enter the name of the person who compared the rules."));
    }
    if !p.confirmed {
        return Err(ApiError::refused("The rules were not signed, because nobody confirmed that they match the firm's page.")
            .hint("Open the firm's current page, compare every number, then tick the box."));
    }
    let mut policy: FirmPolicy = app.need("policies", "set of firm rules", &p.id)?;
    let numbers = [policy.daily_loss_micros, policy.max_loss_micros, policy.profit_target_micros, policy.account_size_micros];
    if numbers.iter().all(Option::is_none) {
        return Err(ApiError::refused("There are no numbers to confirm yet.").hint("Copy the limits from the firm's page first, then sign."));
    }
    check_policy(&policy)?;
    policy.verified_at = Some(ctx.now);
    policy.verified_by = Some(name.into());
    app.save("policies", &policy.id, &policy)?;
    let version = policy.version.unwrap_or(1);
    app.audit(ctx, "policy", &policy.id, format!("Confirmed that version {version} of the rules for {} matches the firm's page.", title(&policy)), on_record(&policy))?;
    Ok(policy)
}

/// `accounts.delete_policy`: Deletes firm rules no account uses.
pub fn delete_policy(app: &mut App, ctx: &Ctx, p: IdParams) -> ApiResult<Empty> {
    let policy: FirmPolicy = app.need("policies", "set of firm rules", &p.id)?;
    let used: Vec<String> = app.all::<FundedAccount>("accounts")?.into_iter().filter(|a| a.policy_id == p.id).map(|a| a.alias).collect();
    if !used.is_empty() {
        return Err(ApiError::refused(format!("These rules are used by {}.", used.join(", "))).hint("Move those accounts to other rules or delete them first."));
    }
    app.remove("policies", &p.id)?;
    app.audit(ctx, "policy", &p.id, format!("Deleted the rules for {}.", title(&policy)), None)?;
    Ok(Empty {})
}

/// `accounts.list`: Funded accounts by nickname.
pub fn list(app: &mut App, _ctx: &Ctx, _p: Empty) -> ApiResult<Vec<FundedAccount>> {
    let mut all: Vec<FundedAccount> = app.all("accounts")?;
    all.sort_by(|a, b| (a.alias.to_lowercase(), &a.id).cmp(&(b.alias.to_lowercase(), &b.id)));
    Ok(all)
}

/// Longest run of digits, reading over the spaces, dots, dashes and similar marks people put between them.
fn longest_number(text: &str) -> usize {
    let (mut best, mut run) = (0, 0);
    for c in text.chars() {
        if c.is_numeric() {
            run += 1;
            best = best.max(run);
        } else if !(c.is_whitespace() || matches!(c, '-' | '.' | '_' | '/' | ',' | '#' | '\u{2011}' | '\u{2013}')) {
            run = 0;
        }
    }
    best
}

/// `accounts.save`: Creates or changes an account.
pub fn save(app: &mut App, ctx: &Ctx, mut p: FundedAccount) -> ApiResult<FundedAccount> {
    p.alias = p.alias.trim().to_string();
    if p.alias.is_empty() || p.alias.chars().count() > 60 {
        return Err(ApiError::invalid("The account needs a nickname of at most 60 characters."));
    }
    // Digits spread over a nickname are as good as a number, so all of them count there.
    if p.alias.chars().filter(|c| c.is_numeric()).count() >= 8 {
        return Err(ApiError::refused("This nickname looks like an account number.").hint("Use a name such as \"Evaluation 1\". Traddy never stores account numbers."));
    }
    let run = p.note.split(|c: char| !c.is_numeric()).map(|r| r.chars().count()).max().unwrap_or(0);
    if run >= 8 || (longest_number(&p.note) >= 12) {
        return Err(ApiError::refused("The note contains something that looks like an account number.").hint("Remove it. Traddy never stores account numbers."));
    }
    if p.note.len() > 5_000 {
        return Err(ApiError::invalid("The note is too long.").hint("Keep it under 5,000 characters."));
    }
    if p.starting_balance_micros <= 0 {
        return Err(ApiError::invalid("The starting balance must be above zero."));
    }
    let policy: FirmPolicy = app.need("policies", "set of firm rules", &p.policy_id)?;
    let others: Vec<FundedAccount> = app.all("accounts")?;
    if others.iter().any(|a| a.id != p.id && a.alias.to_lowercase() == p.alias.to_lowercase()) {
        return Err(ApiError::invalid(format!("Another account is already called \"{}\".", p.alias)).hint("Choose a different nickname."));
    }
    let new = p.id.is_empty();
    if new {
        p.id = app.new_id("account")?;
    } else if !others.iter().any(|a| a.id == p.id) {
        return Err(ApiError::not_found("account", &p.id));
    }
    app.save("accounts", &p.id, &p)?;
    app.audit(ctx, "policy", &p.id, format!("{} an account under the rules for {}.", if new { "Added" } else { "Changed" }, title(&policy)), None)?;
    Ok(p)
}

/// `accounts.delete`: Deletes an account. Its trades stay.
pub fn delete(app: &mut App, ctx: &Ctx, p: IdParams) -> ApiResult<Empty> {
    app.need::<FundedAccount>("accounts", "account", &p.id)?;
    // Without the account its rules would silently stop applying to that session.
    if let Some(s) = app.session_metas()?.iter().find(|s| s.status != SessionStatus::Finished && s.config.account_id.as_deref() == Some(p.id.as_str())) {
        return Err(ApiError::refused(format!("The paper session \"{}\" still follows this account's rules.", s.name)).hint("Finish or delete that session first."));
    }
    app.remove("accounts", &p.id)?;
    app.audit(ctx, "policy", &p.id, "Deleted an account. Its trades stay in the journal.", None)?;
    Ok(Empty {})
}

/// Every release that matters to at least one of the instruments traded. With no trades yet, the whole calendar.
fn news_for(app: &mut App, trades: &[Trade]) -> ApiResult<NewsIndex> {
    let mut ids: Vec<&str> = trades.iter().map(|t| t.instrument_id.as_str()).collect();
    ids.sort_unstable();
    ids.dedup();
    let news = app.news()?;
    let covers = news.first().zip(news.last()).map(|(a, b)| (a.at, b.at));
    let mut wanted = std::collections::HashSet::new();
    for id in &ids {
        // A trade can outlive the instrument it was made in.
        if let Some(i) = app.load::<Instrument>("instruments", id)? {
            wanted.extend(traddy_news::index(&news, &i).events().iter().map(|e| e.event_id.clone()));
        }
    }
    let refs = news
        .iter()
        .filter(|e| ids.is_empty() || wanted.contains(&e.id))
        .map(|e| NewsRef { event_id: e.id.clone(), at: e.at, title: e.title.clone(), impact: e.impact, currency: e.currency.clone() })
        .collect();
    Ok(NewsIndex::new(refs, covers))
}

/// `accounts.status`: Headroom, breaches and what is allowed.
pub fn status(app: &mut App, ctx: &Ctx, p: IdParams) -> ApiResult<AccountStatus> {
    let account: FundedAccount = app.need("accounts", "account", &p.id)?;
    let policy: FirmPolicy = app.need("policies", "set of firm rules", &account.policy_id)?;
    let mut trades: Vec<Trade> = app.all("trades")?;
    trades.retain(|t| t.account_id.as_deref() == Some(account.id.as_str()));
    let news = news_for(app, &trades)?;
    Ok(rules::account_status(&account, &policy, &trades, &news, ctx.now))
}

/// `accounts.simulate`: How often these trades would pass the programme.
pub fn simulate(app: &mut App, ctx: &Ctx, p: AccountSimParams) -> ApiResult<AccountSimResult> {
    let policy: FirmPolicy = app.need("policies", "set of firm rules", &p.policy_id)?;
    if p.runs == 0 || p.runs > 20_000 || p.max_days == 0 || p.max_days > 1_000 {
        return Err(ApiError::invalid("Choose 1 to 20,000 runs over 1 to 1,000 days."));
    }
    let (trades, from) = match p.experiment_id.as_deref().filter(|e| !e.is_empty()) {
        Some(id) => {
            let e = super::research::get(app, ctx, IdParams { id: id.into() })?;
            let trades = e.report.map(|r| r.trades).unwrap_or_default();
            if trades.is_empty() {
                return Err(ApiError::unavailable("This experiment has no trades to use.").hint("Choose one that has finished and traded."));
            }
            (trades, "one experiment's simulated trades, holdout excluded unless it was opened".to_string())
        }
        None => {
            let trades: Vec<Trade> = app.all("trades")?;
            if trades.is_empty() {
                return Err(ApiError::unavailable("The journal has no trades to use.").hint("Trade a paper session, import a statement, or choose an experiment."));
            }
            let reported = trades.iter().filter(|t| t.source == TradeSource::Reported).count();
            let from = format!("the journal: {reported} reported and {} simulated trades", trades.len() - reported);
            (trades, from)
        }
    };
    let synthetic = trades.iter().any(|t| t.provenance == Provenance::Synthetic);
    let mut out = rules::simulate(&policy, &trades, &p)?;
    out.notes.insert(0, format!("The trades come from {from}."));
    if synthetic {
        out.notes.push("Some of these trades were made on synthetic prices, so this says nothing about a real programme.".into());
    }
    Ok(out)
}

/// `accounts.adapters`: Connections and whether each is proven.
pub fn adapters(_app: &mut App, ctx: &Ctx, _p: Empty) -> ApiResult<Vec<AdapterInfo>> {
    Ok(rules::adapters(ctx.host))
}
