use super::*;
use crate::registry::built_in;

fn ins(id: &str) -> Instrument {
    built_in().into_iter().find(|i| i.id == id).unwrap()
}
fn gold(content: &str) -> ApiResult<Parsed> {
    parse(content, &ins("XAUUSD"), Zone::Utc, None)
}
const T: Ms = 1_704_164_640_000; // 2024-01-02 03:04 UTC

#[test]
fn metatrader_4() {
    let text = "2024.01.02,03:04,2063.10,2063.55,2062.90,2063.40,120\r\n2024.01.02,03:05,2063.40,2063.60,2063.00,2063.10,98\r\n";
    let p = parse(text, &ins("XAUUSD"), Zone::BrokerNyClose, None).unwrap();
    assert_eq!((p.format, p.base_tf, p.bars.len()), (BarFormat::Mt4, Tf::M1, 2));
    // The server clock is seven hours ahead of New York: UTC+2 in January.
    assert_eq!(p.bars[0], Bar { t: T - 2 * HOUR, o: 206_310, h: 206_355, l: 206_290, c: 206_340, v: 120, s: 0 });
    // A fixed offset wins over the zone.
    assert_eq!(parse(text, &ins("XAUUSD"), Zone::Tokyo, Some(60)).unwrap().bars[0].t, T - HOUR);
}

#[test]
fn metatrader_5_with_points_as_spread() {
    let text = "<DATE>\t<TIME>\t<OPEN>\t<HIGH>\t<LOW>\t<CLOSE>\t<TICKVOL>\t<VOL>\t<SPREAD>\n\
        2024.01.02\t03:00:00\t37710.25\t37720.50\t37700.00\t37715.75\t250\t0\t180\n\
        2024.01.02\t03:15:00\t37715.75\t37716.00\t37690.00\t37695.00\t0\t44\t200\n";
    let p = parse(text, &ins("US30"), Zone::Utc, None).unwrap();
    assert_eq!((p.format, p.base_tf), (BarFormat::Mt5, Tf::M15));
    // 180 points of 0.01 are 18 ticks of 0.1, and 37710.25 rounds to the nearest tick.
    assert_eq!(p.bars[0], Bar { t: T - 4 * MINUTE, o: 377_103, h: 377_205, l: 377_000, c: 377_158, v: 250, s: 18 });
    assert_eq!(p.bars[1].v, 44, "real volume stands in when there is no tick volume");
    let daily = "<DATE>\t<OPEN>\t<HIGH>\t<LOW>\t<CLOSE>\t<TICKVOL>\t<VOL>\t<SPREAD>\n2024.01.02\t10\t11\t9\t10\t1\t0\t1\n2024.01.03\t10\t11\t9\t10\t1\t0\t1\n";
    assert_eq!(gold(daily).unwrap().base_tf, Tf::D1);
}

#[test]
fn tradingview_unix_and_iso() {
    let unix = "time,open,high,low,close,EMA,Volume\n1704164640,2063.1,2063.5,2062.9,2063.4,2060.1,77\n1704164940,2063.4,2063.6,2063,2063.1,NaN,\n";
    let p = parse(unix, &ins("XAUUSD"), Zone::Tokyo, Some(600)).unwrap();
    assert_eq!((p.format, p.base_tf, p.bars[0].t, p.bars[0].v, p.bars[1].v), (BarFormat::TradingView, Tf::M5, T, 77, 0));
    let iso = "time,open,high,low,close\n2024-01-02T03:04:00+01:00,1,3,1,2\n2024-01-02T04:04:00+01:00,2,3,1,2\n2024-01-02T04:04:00Z,2,3,1,2\n";
    let p = parse(iso, &ins("XAUUSD"), Zone::Tokyo, None).unwrap();
    assert_eq!(p.bars.iter().map(|b| b.t).collect::<Vec<_>>(), [T - HOUR, T, T + HOUR]);
    assert_eq!(p.base_tf, Tf::H1);
}

#[test]
fn generic_any_order_quotes_and_decimal_comma() {
    let text = "\u{feff}Volume;\"Close\";Low;High;Open;Date;Time\r\n5;\"2.063,40\";2062,90;2063,55;2063,10;02.01.2024;03:04\r\n\r\n6;2063,10;2063,00;2063,60;2063,40;02.01.2024;03:09\r\n";
    let p = gold(text).unwrap();
    assert_eq!((p.format, p.base_tf), (BarFormat::Generic, Tf::M5));
    assert_eq!(p.bars[0], Bar { t: T, o: 206_310, h: 206_355, l: 206_290, c: 206_340, v: 5, s: 0 });
    let quoted = "\"Date, local\",\"Date\",\"Open\",\"High\",\"Low\",\"Close\"\nx,2024-01-02 03:04,\"4,000.5\",4001,4000,4000\nx,2024-01-02 03:05,4000,4001,4000,4000\n";
    assert_eq!(gold(quoted).unwrap().bars[0].o, 400_050);
    let compact = "20240102 030400;1;2;1;2;0\n20240102 030500;1;2;1;2;0\n";
    assert_eq!(gold(compact).unwrap().bars[0].t, T);
}

#[test]
fn an_offset_may_carry_the_name_of_its_zone() {
    let text = "Local time,Open,High,Low,Close,Volume\n02.01.2024 04:04:00.000 GMT+0100,1,3,1,2,5\n02.01.2024 04:05:00.000 GMT+0100,2,3,1,2,5\n";
    let first = |text: &str| parse(text, &ins("XAUUSD"), Zone::Tokyo, None).map(|p| p.bars[0].t);
    assert_eq!(first(text).unwrap(), T);
    assert_eq!(first(&text.replace("GMT+0100", "UTC-05:30")).unwrap(), T + 6 * HOUR + 30 * MINUTE);
    assert!(first(&text.replace("GMT+0100", "GMTx")).is_err());
    assert!(gold("time,open,high,low,close\n").unwrap_err().message.contains("no rows"));
}

#[test]
fn slashed_dates_are_never_guessed() {
    let row = |d: &str| format!("{d} 00:00,1,2,1,2,0\n");
    let file = |days: &[&str]| format!("date,open,high,low,close,volume\n{}", days.iter().map(|d| row(d)).collect::<String>());
    let first = |days: &[&str]| gold(&file(days)).map(|p| iso_minute(p.bars[0].t));
    assert_eq!(first(&["12/01/2024", "13/01/2024", "14/01/2024"]).unwrap(), "2024-01-12 00:00");
    assert_eq!(first(&["01/12/2024", "01/13/2024", "01/14/2024"]).unwrap(), "2024-01-12 00:00");
    assert!(first(&["01/02/2024", "01/03/2024"]).unwrap_err().message.contains("March or April"));
}

#[test]
fn clock_changes_keep_every_real_hour() {
    // One full Sunday per change, written on New York and London clocks, hour by hour in real time.
    for (zone, start) in [(Zone::NewYork, utc(2026, 3, 8, 0, 0)), (Zone::London, utc(2026, 3, 29, 0, 0)), (Zone::Sydney, utc(2026, 10, 3, 6, 0))] {
        let mut text = String::from("time,open,high,low,close\n");
        for h in 0..48 {
            text += &format!("{},1,2,1,2\n", iso_minute(zone.to_local(start + h * HOUR)));
        }
        let p = parse(&text, &ins("XAUUSD"), zone, None).unwrap();
        assert!(p.bars.len() == 48 && p.bars.windows(2).all(|w| w[1].t - w[0].t == HOUR), "{zone:?} {}", p.bars.len());
    }
    // In autumn one hour is written twice and cannot be told apart: the second copy is reported as duplicate.
    let mut text = String::from("time,open,high,low,close\n");
    for h in 0..48 {
        text += &format!("{},1,2,1,2\n", iso_minute(Zone::NewYork.to_local(utc(2026, 11, 1, 0, 0) + h * HOUR)));
    }
    let p = parse(&text, &ins("XAUUSD"), Zone::NewYork, None).unwrap();
    assert_eq!((p.bars.len(), p.duplicates), (47, 1));
}

fn many(n: i64) -> Vec<String> {
    (0..n).map(|i| format!("{},4000,4001,3999,4000,1", 1_704_164_640 + i * 60)).collect()
}

#[test]
fn bad_rows_are_named_skipped_and_limited() {
    let mut rows = many(200);
    rows[10] = "1704165240,4000,3990,3999,4000,1".into(); // high below open
    rows[20] = "1704165840,4000,NaN,3999,4000,1".into();
    rows[30] = "not a time,4000,4001,3999,4000,1".into();
    rows[40] = "1704167040,4000,4001".into();
    rows.swap(100, 101);
    rows.push(rows[199].clone());
    let head = "time,open,high,low,close,volume\n".to_string();
    let p = gold(&(head.clone() + &rows.join("\n"))).unwrap();
    assert_eq!((p.bars.len(), p.invalid, p.out_of_order, p.duplicates), (196, 4, 1, 1));
    assert_eq!(p.errors.iter().map(|e| e.line).collect::<Vec<_>>(), [12, 22, 32, 42]);
    assert!(p.bars.windows(2).all(|w| w[0].t < w[1].t));
    // Exactly 5 percent passes, one more does not.
    let with_bad = |bad: usize| {
        let mut r = many(200);
        r.iter_mut().take(bad).for_each(|x| *x = "?,1,1,1,1,1".into());
        gold(&(head.clone() + &r.join("\n")))
    };
    assert_eq!(with_bad(10).unwrap().invalid, 10);
    let e = with_bad(11).unwrap_err();
    assert!(e.message.contains("11 of 200") && e.message.contains("line 2") && e.hint.is_some(), "{e}");
    // The list of errors stops at 50, the count does not.
    let mut r = many(2000);
    r.iter_mut().skip(1).step_by(30).for_each(|x| *x = "?,1,1,1,1,1".into());
    let p = gold(&(head + &r.join("\n"))).unwrap();
    assert_eq!((p.errors.len(), p.invalid), (50, 67));
}

#[test]
fn unusable_files_get_a_reason_and_a_hint() {
    let odd = "time,open,high,low,close\n1704164640,1,2,1,2\n1704164820,1,2,1,2\n";
    let huge = "1,1,1,1,1\n".repeat(MAX_ROWS + 5);
    let price = "time,open,high,low,close\n1704164640,1e300,1e300,1e300,1e300\n1704164700,1e300,1e300,1e300,1e300\n";
    for text in [
        "", "\n\n", "\u{feff}", "hello", "a,b\n1,2", "time,open,high,low\n1,2,3,4\n", "x,open,high,low,close\n1,2,3,4,5\n",
        "time,open,high,low,close\n", "time,open,high,low,close\n1704164640,1,2,1,2\n", "PK\0\0,,,,,\n", odd, &huge, price,
        "1,2,3,4,5,6\n1,2,3,4,5,6\n", "é;é;é;é;é;é", "\"\"\"\"\",,,,,,\n", "2024.01.02,03:04,1\n", "0:0,::,-,/,.\n",
    ] {
        let e = gold(text).unwrap_err();
        assert!(e.hint.is_some() && e.message.ends_with(['.', '?']), "{text:.40}: {e:?}");
    }
    assert!(gold(odd).unwrap_err().message.contains("3 minutes"));
    assert!(gold(&huge).unwrap_err().message.contains("1500000"));
    assert!(parse("x", &ins("GC"), Zone::Utc, Some(9999)).is_err());
}

#[test]
fn random_bytes_never_panic() {
    let mut rng = Rng::new(8);
    let base = "<DATE>\t<TIME>\t<OPEN>\t<HIGH>\t<LOW>\t<CLOSE>\n2024.01.02\t03:00:00\t1\t2\t1\t2\n2024.01.02\t03:01:00\t1\t2\t1\t2\n";
    let other = "time,open,high,low,close\n2024-01-02T03:04:00+01:00,1.5,3,1,2\n02/13/2024 04:04,\"2\",3,1,2\n";
    let alphabet: Vec<char> = "0123456789.,:;-+/TZ\t\n\r\"<> eEé\0".chars().collect();
    for i in 0..4000 {
        let mut c: Vec<char> = if i % 2 == 0 { base } else { other }.chars().collect();
        for _ in 0..1 + rng.below(12) {
            let at = rng.below(c.len() as u64) as usize;
            c[at] = alphabet[rng.below(alphabet.len() as u64) as usize];
        }
        let text: String = c.into_iter().collect();
        let _ = (gold(&text), preview(&text, "", &built_in()));
    }
}

#[test]
fn preview_suggests_without_deciding() {
    let all = built_in();
    let text = "2024.01.02,03:04,4063.10,4063.55,4062.90,4063.40,120\n2024.01.02,03:05,4063.40,4063.60,4063.00,4063.10,98\n".to_string();
    let p = preview(&text, "XAUUSD1.csv", &all).unwrap();
    assert_eq!((p.format, p.base_tf, p.rows_seen, p.decimals), (BarFormat::Mt4, Some(Tf::M1), 2, 2));
    assert_eq!((p.first, p.delimiter.as_str(), p.columns.len(), p.sample[0].len()), (Some(utc(2024, 1, 2, 3, 4)), "comma", 7, 7));
    assert_eq!(p.instrument_guesses[0], "XAUUSD");
    assert!(p.instrument_guesses.iter().any(|g| g == "GC") && !p.instrument_guesses.iter().any(|g| g == "USDJPY" || g == "YM"));
    assert!(p.warnings.iter().any(|w| w.contains("no zone")) && p.warnings.iter().any(|w| w.contains("choose the one")));
    let yen = preview(&text.replace("406", "15"), "x.csv", &all).unwrap();
    // 153.10 could also be silver or the fund, so they are offered too. Gold and the indices are not.
    let has = |id: &str| yen.instrument_guesses.iter().any(|g| g == id);
    assert!(has("USDJPY") && has("QQQ") && !has("XAUUSD") && !has("US30") && !has("6J"));
    // At 2,900 the Nasdaq futures fit as well and have as many decimals. A file called gold still offers gold first.
    let mut by_id = all.clone();
    by_id.sort_by(|a, b| a.id.cmp(&b.id));
    let first = |file: &str, price: &str| preview(&text.replace("406", price), file, &by_id).unwrap().instrument_guesses[0].clone();
    assert_eq!((first("gold.csv", "290"), first("export.csv", "290")), ("XAUUSD".into(), "MNQ".into()));
    assert_eq!((first("My gold, 1m.csv", "290"), first("us100 cash.csv", "2060")), ("XAUUSD".into(), "NAS100".into()));
    assert_eq!((first("MNQ 1m.csv", "2060"), first("download.csv", "2060")), ("MNQ".into(), first("x.csv", "2060")));
    // Only the first 400 rows are read, however long the file is.
    let long = many(1000).join("\n") + "\nbroken";
    assert_eq!(preview(&long, "", &all).unwrap().rows_seen, 400);
}
