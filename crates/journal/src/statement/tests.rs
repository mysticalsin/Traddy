use super::*;
use crate::testkit::trade;
use traddy_market::registry::built_in;

const NOW: Ms = 1_790_000_000_000; // September 2026

fn params(content: &str) -> StatementImportParams {
    StatementImportParams { content: content.into(), file_name: "history.csv".into(), account_id: Some("acc".into()), zone: Zone::Utc, offset_min: None }
}

fn read(content: &str) -> (Vec<Trade>, ImportSummary) {
    import_statement(&params(content), &built_in(), &[], NOW).unwrap()
}

#[test]
fn an_offset_no_place_on_earth_has_is_refused() {
    let with = |o: i32| import_statement(&StatementImportParams { offset_min: Some(o), ..params(MT5_POSITIONS) }, &built_in(), &[], NOW);
    assert_eq!(iso_minute(with(120).unwrap().0[0].entry_at), "2026-03-06 13:30");
    for o in [841, -841, 1_000_000_000, i32::MIN] {
        assert!(with(o).unwrap_err().message.contains("between -14 and +14 hours"));
    }
}

/// Entry and exit minute, direction, quantity, prices, gross, cost and net, in whole currency units.
fn row(t: &Trade) -> String {
    format!(
        "{} {:?} {} {} {} -> {} {} | {:.2} {:.2} {:.2}",
        t.instrument_id,
        t.direction,
        t.qty,
        iso_minute(t.entry_at),
        t.entry_price,
        iso_minute(t.exit_at),
        t.exit_price,
        t.gross_micros as f64 / 1e6,
        t.commission_micros as f64 / 1e6,
        t.net_micros as f64 / 1e6
    )
}

const MT5_POSITIONS: &str = "\
Trade History Report;;;;;;;;;;;;
Name:;;;Jane Example;;;;;;;;;
Account:;;;55512345 (USD, Demo);;;;;;;;;
Positions;;;;;;;;;;;;
Time;Position;Symbol;Type;Volume;Price;S / L;T / P;Time;Price;Commission;Swap;Profit
2026.03.06 15:30:00;9001;XAUUSD.r;buy;0.50;2 650.00;2 645.00;2 660.00;2026.03.06 16:00:00;2 660.00;-3.50;0.00;500.00
2026.03.09 15:30:00;9002;US30.cash;sell;1.00;42 000.0;;;2026.03.09 17:30:00;42 050.0;0.00;-1.25;-50.00
Orders;;;;;;;;;;;;
Open Time;Order;Symbol;Type;Volume;Price;S / L;T / P;Time;State;Comment;;
2026.03.06 15:30:00;9101;XAUUSD.r;buy;0.50 / 0.50;market;;;2026.03.06 15:30:00;filled;;;
Deals;;;;;;;;;;;;
Time;Deal;Symbol;Type;Direction;Volume;Price;Order;Commission;Fee;Swap;Profit;Balance
2026.03.06 15:30:00;9201;XAUUSD.r;buy;in;0.50;2 650.00;9101;-1.75;0;0.00;0.00;10 000.00
2026.03.06 16:00:00;9202;XAUUSD.r;sell;out;0.50;2 660.00;9102;-1.75;0;0.00;500.00;10 496.50
Balance:;;;10 445.25;;;;;;;;;
";

#[test]
fn metatrader_5_positions_on_the_server_clock() {
    let p = StatementImportParams { zone: Zone::BrokerNyClose, ..params(MT5_POSITIONS) };
    let (t, s) = import_statement(&p, &built_in(), &[], NOW).unwrap();
    // The clocks change between the two trades: two hours ahead of UTC on Friday, three on Monday.
    assert_eq!(t.iter().map(row).collect::<Vec<_>>(), [
        "XAUUSD Long 0.5 2026-03-06 13:30 2650 -> 2026-03-06 14:00 2660 | 500.00 3.50 496.50",
        "US30 Short 1 2026-03-09 12:30 42000 -> 2026-03-09 14:30 42050 | -50.00 1.25 -51.25",
    ]);
    assert_eq!((s.imported, s.errors.len(), s.duplicates), (2, 0, 0), "{s:?}");
    assert_eq!((t[0].stop_loss, t[0].take_profit, t[0].risk_micros), (Some(2645.0), Some(2660.0), Some(253_500_000)));
    assert!((t[0].r.unwrap() - 496.5 / 253.5).abs() < 1e-9);
    assert_eq!((t[1].stop_loss, t[1].r), (None, None));
    assert!(t.iter().all(|t| t.source == TradeSource::Reported && t.provenance == Provenance::Reported && t.account_id.as_deref() == Some("acc")));
    assert!(s.notes.iter().any(|n| n.contains("Positions were used")));
}

#[test]
fn account_numbers_names_and_tickets_are_not_kept() {
    let p = StatementImportParams { file_name: "ReportHistory-55512345.csv".into(), ..params(MT5_POSITIONS) };
    let json = serde_json::to_string(&import_statement(&p, &built_in(), &[], NOW).unwrap()).unwrap();
    for secret in ["Jane", "55512345", "9001", "9201"] {
        assert!(!json.contains(secret), "{secret} leaked");
    }
}

#[test]
fn metatrader_5_deals_with_partial_closes_and_a_reversal() {
    let (t, s) = read("\
Time\tDeal\tSymbol\tType\tDirection\tVolume\tPrice\tOrder\tCommission\tFee\tSwap\tProfit\tBalance\tComment
2026.02.02 08:00:00\t1\t\tbalance\t\t\t\t\t0.00\t0.00\t0.00\t10 000.00\t10 000.00\tdeposit
2026.02.02 09:00:00\t2\tXAUUSD\tbuy\tin\t1.00\t2 600.00\t2\t-4.00\t0.00\t0.00\t0.00\t9 996.00\t
2026.02.02 10:00:00\t3\tXAUUSD\tsell\tout\t0.25\t2 610.00\t3\t-1.00\t0.00\t0.00\t250.00\t10 245.00\t
2026.02.02 11:00:00\t4\tXAUUSD\tsell\tin/out\t1.00\t2 590.00\t4\t-4.00\t0.00\t0.00\t-750.00\t9 491.00\t
2026.02.02 12:00:00\t5\tXAUUSD\tbuy\tout\t0.25\t2 580.00\t5\t-1.00\t0.00\t-0.50\t250.00\t9 739.50\t
2026.02.03 12:00:00\t6\tUS30\tbuy\tin\t1.00\t42 000.0\t6\t0.00\t0.00\t0.00\t0.00\t9 739.50\t
2026.02.03 12:30:00\t7\tNAS100\tsell\tout\t1.00\t21 000.0\t7\t0.00\t0.00\t0.00\t10.00\t9 749.50\t
");
    assert_eq!(t.iter().map(row).collect::<Vec<_>>(), [
        "XAUUSD Long 0.25 2026-02-02 09:00 2600 -> 2026-02-02 10:00 2610 | 250.00 2.00 248.00",
        "XAUUSD Long 0.75 2026-02-02 09:00 2600 -> 2026-02-02 11:00 2590 | -750.00 6.00 -756.00",
        "XAUUSD Short 0.25 2026-02-02 11:00 2590 -> 2026-02-02 12:00 2580 | 250.00 2.50 247.50",
    ]);
    // One deposit and one entry that is still open.
    assert_eq!((s.skipped, s.errors.len(), s.errors[0].line), (2, 1, 8), "{s:?}");
    assert!(s.errors[0].message.contains("no matching entry"));
}

#[test]
fn several_open_entries_are_paired_oldest_first_and_said_so() {
    let (t, s) = read("\
Time,Deal,Symbol,Type,Direction,Volume,Price,Order,Commission,Swap,Profit
2026.02.02 11:00:00,4,XAUUSD,sell,out,1.50,\"2,620.00\",4,0,0,2500.00
2026.02.02 10:00:00,3,XAUUSD,buy,in,1.00,\"2,606.00\",3,0,0,0
2026.02.02 09:00:00,2,XAUUSD,buy,in,1.00,\"2,600.00\",2,0,0,0
");
    // Newest-first files work too. 1.0 at 2600 and 0.5 at 2606 average 2602.
    assert_eq!(t.iter().map(row).collect::<Vec<_>>(), ["XAUUSD Long 1.5 2026-02-02 09:00 2602 -> 2026-02-02 11:00 2620 | 2500.00 0.00 2500.00"]);
    assert!(s.notes.iter().any(|n| n.contains("oldest first")));
    assert_eq!(s.skipped, 1, "half of the second entry is still open");
}

#[test]
fn metatrader_4_closed_transactions() {
    let (t, s) = read("\
Account: 777123,Name: John Sample,Currency: USD
Closed Transactions:
Ticket,Open Time,Type,Size,Item,Price,S / L,T / P,Close Time,Price,Commission,Taxes,Swap,Profit
11,2026.01.05 08:00,balance,Deposit,,,,,,,,,,5 000.00
12,2026.01.05 09:15,sell,0.10,usdjpym,157.250,157.500,0.000,2026.01.05 11:45,156.750,-0.70,0.00,0.10,31.90
13,2026.01.05 12:00,buy limit,0.10,xauusd,2500.00,0.00,0.00,2026.01.05 13:00,2600.00,cancelled,,,
Closed P/L:,,,,,,,,,,,,,31.90
Open Trades:
Ticket,Open Time,Type,Size,Item,Price,S / L,T / P,,Price,Commission,Taxes,Swap,Profit
14,2026.01.06 09:15,buy,0.10,xauusd,2600.00,0.00,0.00,,2610.00,0,0,0,100.00
Summary:
");
    assert_eq!(t.iter().map(row).collect::<Vec<_>>(), ["USDJPY Short 0.1 2026-01-05 09:15 157.25 -> 2026-01-05 11:45 156.75 | 31.90 0.60 31.30"]);
    assert_eq!((s.imported, s.skipped, s.errors.len()), (1, 2, 0), "{s:?}");
    assert_eq!((t[0].stop_loss, t[0].take_profit), (Some(157.5), None));
}

const TRADING_VIEW: &str = "\
Trade #,Type,Signal,Date/Time,Price USD,Contracts,Profit USD,Profit %,Cum. Profit USD,Cum. Profit %
1,Exit Long,TP,2026-04-01 15:30,2670.50,2,41.00,0.77,41.00,0.41
1,Entry Long,L,2026-04-01 14:30,2650.00,2,,,,
2,Entry Short,S,2026-04-02 14:30,2660.00,2,,,,
2,Exit Short,SL,2026-04-02 15:00,2665.00,2,-10.00,-0.19,31.00,0.31
3,Entry Long,L,2026-04-03 14:30,2660.00,2,,,,
3,Exit Long,Open,,,,,,,
";

#[test]
fn tradingview_needs_the_symbol_from_the_file_name() {
    let p = StatementImportParams { file_name: "Breakout_OANDA_XAUUSD_2026-04-05.csv".into(), ..params(TRADING_VIEW) };
    let (t, s) = import_statement(&p, &built_in(), &[], NOW).unwrap();
    assert_eq!(t.iter().map(row).collect::<Vec<_>>(), [
        "XAUUSD Long 2 2026-04-01 14:30 2650 -> 2026-04-01 15:30 2670.5 | 41.00 0.00 41.00",
        "XAUUSD Short 2 2026-04-02 14:30 2660 -> 2026-04-02 15:00 2665 | -10.00 0.00 -10.00",
    ]);
    assert_eq!((s.skipped, s.errors.len()), (1, 0), "{s:?}");
    assert!(s.notes.iter().any(|n| n.contains("not real fills")));
    for name in ["list.csv", "XAUUSD_vs_US30.csv"] {
        let (t, s) = import_statement(&StatementImportParams { file_name: name.into(), ..params(TRADING_VIEW) }, &built_in(), &[], NOW).unwrap();
        assert_eq!((t.len(), s.errors.len()), (0, 2), "{name} must not be guessed");
    }
}

#[test]
fn newer_tradingview_columns() {
    let csv = "Trade #,Type,Date and time,Signal,Price USD,Position size (qty),Position size (value),Net P&L USD,Net P&L %,Cumulative P&L USD\n\
        1,Entry long,2026-04-01 14:30,L,2650,2,5300,41,0.77,41\n1,Exit long,2026-04-01 15:30,TP,2670.5,2,5300,41,0.77,41\n";
    let p = StatementImportParams { file_name: "S_OANDA_XAUUSD.csv".into(), ..params(csv) };
    let (t, _) = import_statement(&p, &built_in(), &[], NOW).unwrap();
    assert_eq!((t.len(), t[0].qty, t[0].net_micros), (1, 2.0, 41_000_000));
}

#[test]
fn generic_headers_in_any_order_with_decimal_commas() {
    let (t, s) = read("\
Profit;Symbol;Close Price;Close Time;Side;Commission;Quantity;Target;Stop;Open Price;Open Time;Swap
\"1.000,50\";NQ;21050,25;25/03/2026 15:00;Long;4,50;1;21100;21000;21000,25;25/03/2026 14:00;0
;MNQM2026;21000;03/04/2026 15:00;short;0;2;;;21010;03/04/2026 14:00;0
");
    assert_eq!(t.iter().map(row).collect::<Vec<_>>(), [
        "NQ Long 1 2026-03-25 14:00 21000.25 -> 2026-03-25 15:00 21050.25 | 1000.50 4.50 996.00",
        "MNQ Short 2 2026-04-03 14:00 21010 -> 2026-04-03 15:00 21000 | 40.00 0.00 40.00",
    ]);
    assert!(s.notes.iter().any(|n| n.starts_with("1 trade had no profit")), "{:?}", s.notes);
    assert!(s.errors.is_empty(), "{:?}", s.errors);
}

const HEAD: &str = "open time,close time,symbol,side,quantity,open price,close price,stop,profit\n";

#[test]
fn symbols_are_never_guessed() {
    let (t, s) = read(&format!("{HEAD}\
2026-03-06 10:00,2026-03-06 11:00,gold,buy,1,2600,2601,,100
2026-03-06 10:00,2026-03-06 11:00,EURUSD,buy,1,1.1,1.2,,100
2026-03-06 10:00,2026-03-06 11:00,XAUUSDm,buy,1,2600,2601,,100
"));
    assert_eq!((t.len(), s.errors.len()), (1, 2));
    assert!(s.errors[0].line == 2 && s.errors[0].message.contains("more than one instrument") && s.errors[0].message.contains("MGC"));
    assert!(s.errors[1].line == 3 && s.errors[1].message.contains("alias"));
}

#[test]
fn the_reported_profit_wins_and_a_large_gap_is_noted() {
    let (t, s) = read(&format!("{HEAD}2026-03-06 10:00,2026-03-06 11:00,XAUUSD,buy,1,2600,2610,2595,100\n"));
    // Ten dollars on one 100 oz lot is 1,000. The file says 100, so its lot is a tenth of ours, and so is its risk.
    assert_eq!((t[0].net_micros, t[0].risk_micros), (100_000_000, Some(50_000_000)));
    assert!(s.notes.iter().any(|n| n.contains("100.00 reported, 1000.00 computed")), "{:?}", s.notes);
    let (_, s) = read(&format!("{HEAD}2026-03-06 10:00,2026-03-06 11:00,XAUUSD,buy,1,2600,2610,,995\n"));
    assert!(s.notes.is_empty(), "{:?}", s.notes);
}

#[test]
fn a_stop_past_the_entry_gives_no_r() {
    let (t, s) = read(&format!("{HEAD}2026-03-06 10:00,2026-03-06 11:00,XAUUSD,buy,1,2600,2610,2600,1000\n"));
    assert_eq!((t[0].stop_loss, t[0].risk_micros, t[0].r), (Some(2600.0), None, None));
    assert!(s.notes.iter().any(|n| n.contains("no R")));
}

#[test]
fn importing_twice_adds_nothing() {
    let first = read(MT5_POSITIONS).0;
    let (t, s) = import_statement(&params(MT5_POSITIONS), &built_in(), &first, NOW).unwrap();
    assert_eq!((t.len(), s.imported, s.duplicates), (0, 0, 2));
    // Another account may hold the same trade; a simulated trade is never a duplicate of a reported one.
    let other = StatementImportParams { account_id: Some("other".into()), ..params(MT5_POSITIONS) };
    let (t, _) = import_statement(&other, &built_in(), &first, NOW).unwrap();
    assert_eq!(t.len(), 2);
    assert!(t.iter().all(|t| !first.iter().any(|f| f.id == t.id)), "ids must stay unique");
    let paper: Vec<Trade> = first.iter().cloned().map(|t| Trade { source: TradeSource::Paper, ..t }).chain([trade(1, 0, 1.0)]).collect();
    assert_eq!(import_statement(&params(MT5_POSITIONS), &built_in(), &paper, NOW).unwrap().1.duplicates, 0);
}

#[test]
fn equal_fills_with_their_own_tickets_are_two_trades() {
    let line = |n: u32| format!("{n},2026-03-06 10:00,2026-03-06 11:00,XAUUSD,buy,1,2600,2601,100\n");
    let head = "ticket,open time,close time,symbol,side,quantity,open price,close price,profit\n";
    let two = format!("{head}{}{}", line(1), line(2));
    let (t, s) = read(&two);
    assert_eq!((t.len(), s.duplicates), (2, 0));
    assert_ne!(t[0].id, t[1].id);
    assert_eq!(import_statement(&params(&two), &built_in(), &t, NOW).unwrap().1.duplicates, 2);
    assert_eq!(read(&format!("{head}{}{}", line(1), line(1))).1.duplicates, 1);
}

#[test]
fn bad_rows_are_named_and_the_rest_is_kept() {
    let (t, s) = read(&format!("{HEAD}\
2026-03-06 10:00,2026-03-06 09:00,XAUUSD,buy,1,2600,2601,,1
2026-03-06 10:00,2026-03-06 11:00,XAUUSD,buy,0,2600,2601,,1
2026-03-06 10:00,2026-03-06 11:00,XAUUSD,hold,1,2600,2601,,1
2026-03-06 10:00,2026-03-06 11:00,XAUUSD,buy,1,2,600,2601,,1
2026-03-06 10:00,2026-03-06 11:00,XAUUSD,buy,1,abc,2601,,1
2036-03-06 10:00,2036-03-06 11:00,XAUUSD,buy,1,2600,2601,,1
2026-03-06 10:00,2026-03-06 11:00,XAUUSD,buy,99999999999,99999999999,1,,1
2026-03-06 10:00,2026-03-06 11:00,XAUUSD,buy,1,0.001,2601,,1
2026-03-06 10:00,2026-03-06 11:00,XAUUSD,buy,1,2600,2601,,100
"));
    let found: Vec<(u32, &str)> = s.errors.iter().map(|e| (e.line, e.message.split('.').next().unwrap())).collect();
    assert_eq!(found[..6], [
        (2, "The close is before the open"),
        (3, "The quantity must be more than zero"),
        (4, "The side is neither buy nor sell"),
        (5, "The row has more cells than the header has columns"),
        (6, "The open price is not a number"),
        (7, "The close is in the future"),
    ]);
    assert_eq!(t.last().map(|t| t.net_micros), Some(100_000_000));
    assert!(s.errors.iter().any(|e| e.line == 9), "a price below one tick: {:?}", s.errors);
}

#[test]
fn hopeless_files_get_a_sentence_and_a_hint() {
    for (content, part) in [
        ("", "empty"),
        ("  \n ", "empty"),
        ("<html><table></table></html>", "web page"),
        ("hello", "No table"),
        ("time,symbol,side,quantity,open price\n1,2,3,4,5\n", "close time, close price"),
    ] {
        let e = import_statement(&params(content), &built_in(), &[], NOW).unwrap_err();
        assert!(e.message.contains(part), "{}", e.message);
        assert!(e.hint.is_some());
    }
    assert_eq!(read(HEAD).1.imported, 0);
}

#[test]
fn random_damage_never_panics() {
    let mut rng = Rng::new(3);
    for base in [MT5_POSITIONS, TRADING_VIEW, HEAD] {
        for _ in 0..300 {
            let mut c: Vec<char> = base.chars().collect();
            for _ in 0..8 {
                let i = rng.below(c.len() as u64) as usize;
                c[i] = ['"', ';', ',', '\n', '9', '-', 'é', '.', '\0', 'e'][rng.below(10) as usize];
            }
            let _ = import_statement(&params(&c.into_iter().collect::<String>()), &built_in(), &[], NOW);
        }
    }
}

#[test]
fn no_line_of_a_damaged_file_disappears_without_a_word() {
    let row = |hour: u32| format!("2026-02-02 0{hour}:00,2026-02-02 0{hour}:30,XAUUSD,buy,1,2600,2601\n");
    let head = "open time,close time,symbol,side,quantity,open price,close price\n";
    let (t, s) = read(&format!("{head}{}12,7\n{}broken row\n{}{}", row(1), row(2), row(3), row(4)));
    assert_eq!((t.len(), s.errors.len(), s.errors[0].line), (2, 1, 5), "{s:?}");
    assert!(s.errors[0].message.contains("the 2 rows after it were not read"), "{s:?}");
    assert!(s.notes.iter().any(|n| n.starts_with("Line 3 is too short")), "{s:?}");
}
