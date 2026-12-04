//! "Statement Wrapped": a year-in-review style summary of a whole statement.
//! Deterministic, built from the already parsed transactions (no AI).

use crate::engine::ParsedDoc;
use crate::model::{Direction, Transaction};
use chrono::{Datelike, NaiveDate, Timelike};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Serialize)]
pub struct Wrapped {
    pub ok: bool,
    pub currency: Cur,
    pub period: Option<Period>,
    pub counts: Counts,
    pub totals: Totals,
    pub active_days: usize,
    pub top_spend: Vec<Ranked>,
    pub top_senders: Vec<Ranked>,
    pub biggest_out: Option<Single>,
    pub biggest_in: Option<Single>,
    pub biggest_day: Option<Day>,
    pub months: Vec<Month>,
    pub biggest_month: Option<usize>,
    pub weekday: Option<Weekday>,
    pub time: Option<TimeOfDay>,
    pub categories: Vec<Cat>,
    pub people_paid: usize,
    pub persona: Persona,
}

#[derive(Debug, Serialize)]
pub struct Cur {
    pub symbol: String,
    pub code: String,
}
#[derive(Debug, Serialize)]
pub struct Period {
    pub first: String,
    pub last: String,
    pub days: i64,
}
#[derive(Debug, Serialize)]
pub struct Counts {
    pub total: usize,
    pub debits: usize,
    pub credits: usize,
}
#[derive(Debug, Serialize)]
pub struct Totals {
    pub out: f64,
    #[serde(rename = "in")]
    pub inflow: f64,
    pub net: f64,
    pub avg_per_day_out: f64,
}
#[derive(Debug, Serialize, Clone)]
pub struct Ranked {
    pub name: String,
    pub total: f64,
    pub count: usize,
    /// Share of all money out (or in, for senders), 0..1.
    pub share: f64,
}
#[derive(Debug, Serialize)]
pub struct Single {
    pub amount: f64,
    pub name: String,
    pub date: Option<String>,
}
#[derive(Debug, Serialize)]
pub struct Day {
    pub date: String,
    pub out: f64,
    pub count: usize,
}
#[derive(Debug, Serialize)]
pub struct Month {
    pub ym: String,
    pub label: String,
    pub out: f64,
    #[serde(rename = "in")]
    pub inflow: f64,
}
#[derive(Debug, Serialize)]
pub struct Weekday {
    /// 0 = Monday .. 6 = Sunday.
    pub top: usize,
    pub share: f64,
    pub totals: [f64; 7],
}
#[derive(Debug, Serialize)]
pub struct TimeOfDay {
    /// "morning" | "afternoon" | "evening" | "night"
    pub top: &'static str,
    pub top_share: f64,
    pub night_share: f64,
    /// Share of payments by count: morning, afternoon, evening, night.
    pub shares: [f64; 4],
}
#[derive(Debug, Serialize)]
pub struct Cat {
    pub key: &'static str,
    pub label: &'static str,
    pub total: f64,
    pub share: f64,
    pub count: usize,
}
#[derive(Debug, Serialize)]
pub struct Persona {
    pub key: &'static str,
    pub title: &'static str,
    pub line: String,
}

// ----------------------------- categories -----------------------------

struct CatDef {
    key: &'static str,
    label: &'static str,
    /// Lowercase needles matched at the start of a word. A leading '=' means
    /// the needle must be a whole word ("=glo" will not match "global").
    words: &'static [&'static str],
}

/// Checked in order; the first hit wins.
const CATS: &[CatDef] = &[
    CatDef {
        key: "savings",
        label: "Savings",
        words: &[
            "auto-save", "autosave", "owealth", "savings", "save to", "piggyvest", "cowrywise", "fixed deposit",
            "spend and save", "safebox", "target save", "moneybox", "pot transfer", "investment", "=isa", "fixed save",
        ],
    },
    CatDef {
        key: "betting",
        label: "Betting",
        words: &[
            "betting", "sportybet", "bet9ja", "bet365", "betway", "1xbet", "betking", "msport", "paddy power",
            "william hill", "ladbrokes", "betfair", "sky bet", "skybet", "lottery", "lotto", "casino", "nairabet",
            "betano", "merrybet", "football.com", "=bet",
        ],
    },
    CatDef {
        key: "food",
        label: "Food and groceries",
        words: &[
            "chicken republic", "food concepts", "kfc", "domino", "pizza", "restaurant", "eatery", "kitchen", "food",
            "shawarma", "bukka", "cafe", "coffee", "starbucks", "mcdonald", "burger", "nando", "greggs",
            "pret a manger", "=pret", "tesco", "sainsbury", "asda", "aldi", "lidl", "morrisons", "waitrose", "co-op",
            "shoprite", "=spar", "supermarket", "grocer", "bakery", "deliveroo", "just eat", "uber eats", "ubereats",
            "glovo", "chowdeck", "mr biggs", "tantalizers", "sweet sensation", "kilimanjaro", "cold stone", "suya",
            "lunch", "dinner", "breakfast", "=costa", "=subway", "wetherspoon",
        ],
    },
    CatDef {
        key: "airtime",
        label: "Airtime and data",
        words: &[
            "airtime", "mobile data", "data bundle", "data plan", "recharge", "top-up", "topup", "top up", "=mtn",
            "datamtn", "=glo", "airtel", "9mobile", "etisalat", "vodafone", "=ee", "=o2", "giffgaff", "=data",
        ],
    },
    CatDef {
        key: "bills",
        label: "Bills and subscriptions",
        words: &[
            "electricity", "prepaid", "=phcn", "ikeja electric", "ekedc", "ikedc", "aedc", "dstv", "gotv",
            "startimes", "showmax", "netflix", "spotify", "apple.com/bill", "itunes", "youtube", "amazon prime",
            "prime video", "disney", "council tax", "tv licence", "water", "british gas", "octopus energy", "=edf",
            "e.on", "=bt", "sky digital", "virgin media", "broadband", "internet", "=rent", "insurance", "=tv",
            "subscription", "utility", "utilities", "lawma", "school fees", "tuition", "=gym", "puregym", "mortgage",
        ],
    },
    CatDef {
        key: "transport",
        label: "Transport",
        words: &[
            "=uber", "=bolt", "=taxi", "indrive", "lagride", "fuel", "petrol", "filling station", "=nnpc", "=shell",
            "=esso", "=tfl", "trainline", "national rail", "=train", "railway", "=bus", "=brt", "parking", "=toll",
            "airline", "air peace", "ryanair", "easyjet", "british airways", "flight", "arriva", "stagecoach",
            "transport", "oando", "conoil",
        ],
    },
    CatDef {
        key: "cash",
        label: "Cash",
        words: &["=atm", "cash withdrawal", "cashpoint", "=cash", "withdrawal"],
    },
    CatDef {
        key: "shopping",
        label: "Shopping",
        words: &[
            "amazon", "amzn", "jumia", "konga", "ebay", "aliexpress", "temu", "shein", "asos", "zara", "h&m",
            "primark", "argos", "ikea", "currys", "john lewis", "=boots", "superdrug", "tk maxx", "nike", "adidas",
            "apple store", "=store", "=stores", "boutique", "=mall", "market", "pharmacy", "paypal", "=shop",
        ],
    },
    CatDef {
        key: "fees",
        label: "Fees and charges",
        words: &[
            "charge", "=fee", "=fees", "=vat", "stamp duty", "sms alert", "commission", "maintenance", "=levy",
            "=emtl", "overdraft", "interest",
        ],
    },
    CatDef {
        key: "people",
        label: "People and transfers",
        words: &[
            "transfer", "=trf", "=tfr", "=fpo", "=fps", "faster payment", "sent to", "send money", "payment to",
            "=nip", "standing order", "=so",
        ],
    },
];

const OTHER: CatDef = CatDef { key: "other", label: "Everything else", words: &[] };

/// Well-known names that should read the same however the bank wrote them.
const BRANDS: &[(&str, &str)] = &[
    ("chicken republic", "Chicken Republic"),
    ("=kfc", "KFC"),
    ("domino", "Domino's"),
    ("mcdonald", "McDonald's"),
    ("starbucks", "Starbucks"),
    ("nando", "Nando's"),
    ("greggs", "Greggs"),
    ("tesco", "Tesco"),
    ("sainsbury", "Sainsbury's"),
    ("=asda", "Asda"),
    ("=aldi", "Aldi"),
    ("=lidl", "Lidl"),
    ("morrisons", "Morrisons"),
    ("waitrose", "Waitrose"),
    ("shoprite", "Shoprite"),
    ("deliveroo", "Deliveroo"),
    ("just eat", "Just Eat"),
    ("uber eats", "Uber Eats"),
    ("ubereats", "Uber Eats"),
    ("chowdeck", "Chowdeck"),
    ("glovo", "Glovo"),
    ("sportybet", "SportyBet"),
    ("bet9ja", "Bet9ja"),
    ("bet365", "bet365"),
    ("betway", "Betway"),
    ("1xbet", "1xBet"),
    ("betking", "BetKing"),
    ("paddy power", "Paddy Power"),
    ("william hill", "William Hill"),
    ("dstv", "DStv"),
    ("gotv", "GOtv"),
    ("showmax", "Showmax"),
    ("netflix", "Netflix"),
    ("spotify", "Spotify"),
    ("=mtn", "MTN"),
    ("datamtn", "MTN"),
    ("airtel", "Airtel"),
    ("9mobile", "9mobile"),
    ("vodafone", "Vodafone"),
    ("=uber", "Uber"),
    ("=bolt", "Bolt"),
    ("trainline", "Trainline"),
    ("=tfl", "TfL"),
    ("ryanair", "Ryanair"),
    ("easyjet", "easyJet"),
    ("amazon", "Amazon"),
    ("amzn", "Amazon"),
    ("jumia", "Jumia"),
    ("konga", "Konga"),
    ("ebay", "eBay"),
    ("paypal", "PayPal"),
    ("=ikea", "IKEA"),
    ("argos", "Argos"),
    ("primark", "Primark"),
    ("piggyvest", "PiggyVest"),
    ("cowrywise", "Cowrywise"),
];

/// Bank shorthand that sits in front of the real name ("DD THAMES WATER").
const LEAD_WORDS: &[&str] = &[
    "vis", "visa", "dd", "so", "fpi", "fpo", "fps", "bgc", "atm", "pos", "card", "transfer", "trf", "tfr",
    "payment", "payments", "purchase", "direct", "debit", "credit", "standing", "order", "deb", "dpc", "cpt",
    "chq", "web", "online", "bank", "faster", "nip", "ussd", "inward", "outward", "giro", "contactless", "pymt",
    "pmt", "via", "ref", "received", "sent", "bill", "to", "from", "of", "salary",
];

fn word_match(hay: &str, needle: &str) -> bool {
    let (needle, whole) = match needle.strip_prefix('=') {
        Some(n) => (n, true),
        None => (needle, false),
    };
    let bytes = hay.as_bytes();
    let mut start = 0;
    while let Some(p) = hay[start..].find(needle) {
        let i = start + p;
        let end = i + needle.len();
        let before_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
        let after_ok = !whole || end >= bytes.len() || !bytes[end].is_ascii_alphanumeric();
        if before_ok && after_ok {
            return true;
        }
        start = end;
    }
    false
}

fn category(lower: &str) -> &'static CatDef {
    CATS.iter().find(|c| c.words.iter().any(|w| word_match(lower, w))).unwrap_or(&OTHER)
}

fn pretty_token(tok: &str) -> String {
    let t = tok.trim_matches(|c: char| !c.is_alphanumeric());
    if t.is_empty() {
        return String::new();
    }
    // Two-letter initials stay as written ("TV", "JD").
    if t.chars().count() <= 2 && t.chars().all(|c| c.is_uppercase()) {
        return t.to_string();
    }
    // Mixed case in the source is deliberate ("DStv", "McKay").
    if t.chars().any(|c| c.is_lowercase()) && t.chars().skip(1).any(|c| c.is_uppercase()) {
        return t.to_string();
    }
    let mut out = String::with_capacity(t.len());
    let mut upper_next = true;
    for c in t.chars() {
        if upper_next {
            out.extend(c.to_uppercase());
        } else {
            out.extend(c.to_lowercase());
        }
        upper_next = c == '-';
    }
    out
}

/// Who a transaction was with, as a short display name, and whether the
/// description named them directly ("Transfer to X", "Payment from X").
fn counterparty(desc: &str, lower: &str) -> (String, bool) {
    if let Some((_, display)) = BRANDS.iter().find(|(needle, _)| word_match(lower, needle)) {
        return (display.to_string(), false);
    }
    let seg = desc.split('|').map(str::trim).find(|s| !s.is_empty()).unwrap_or(desc);
    // Keep what comes before the first separator that starts a reference or place.
    let mut head = seg;
    for sep in [" - ", ",", "/", "*", "(", "  "] {
        if let Some(i) = head.find(sep) {
            if i > 0 {
                head = &head[..i];
            }
        }
    }
    let toks: Vec<&str> = head.split_whitespace().collect();
    let mut directed = false;
    let mut rest: &[&str] = &toks;
    if let Some(i) = toks.iter().take(4).position(|t| {
        let l = t.to_lowercase();
        l == "to" || l == "from"
    }) {
        if i + 1 < toks.len() {
            rest = &toks[i + 1..];
            directed = true;
        }
    }
    if !directed {
        let skip = toks
            .iter()
            .take_while(|t| {
                let l = t.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
                l.is_empty() || LEAD_WORDS.contains(&l.as_str())
            })
            .count();
        if skip < toks.len() {
            rest = &toks[skip..];
        }
    }
    let mut words: Vec<String> = Vec::new();
    for (i, t) in rest.iter().enumerate() {
        let l = t.to_lowercase();
        if i > 0 && (l == "on" || l == "ref" || l == "at") {
            break;
        }
        if t.chars().any(|c| c.is_ascii_digit()) {
            if words.is_empty() {
                continue;
            }
            break;
        }
        let p = pretty_token(t);
        if !p.is_empty() {
            words.push(p);
        }
        if words.len() == 3 {
            break;
        }
    }
    if words.is_empty() {
        return ("Unlabelled".to_string(), false);
    }
    (words.join(" "), directed)
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn share(part: f64, whole: f64) -> f64 {
    if whole > 0.0 {
        ((part / whole) * 1000.0).round() / 1000.0
    } else {
        0.0
    }
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

#[derive(Default)]
struct Agg {
    name: String,
    total: f64,
    count: usize,
}

fn ranked(map: HashMap<String, Agg>, whole: f64, take: usize) -> Vec<Ranked> {
    let mut v: Vec<Agg> = map.into_values().collect();
    v.sort_by(|a, b| b.total.partial_cmp(&a.total).unwrap_or(std::cmp::Ordering::Equal).then(a.name.cmp(&b.name)));
    v.into_iter()
        .take(take)
        .map(|a| Ranked { share: share(a.total, whole), name: a.name, total: round2(a.total), count: a.count })
        .collect()
}

/// Build the Wrapped summary. `None` when there is too little to say.
pub fn build(doc: &ParsedDoc) -> Option<Wrapped> {
    let mut debits: Vec<&Transaction> = doc.txns.iter().filter(|t| t.direction == Direction::Debit).collect();
    let mut credits: Vec<&Transaction> = doc.txns.iter().filter(|t| t.direction == Direction::Credit).collect();

    // Sweep accounts (OPay OWealth): money goes to savings and comes straight back before
    // each spend. Those round trips are not spending or income; only what stayed saved counts.
    let back_from_savings: f64 = credits.iter().filter(|t| crate::engine::is_internal(&t.description)).map(|t| t.amount).sum();
    let mut net_saved = 0.0;
    if back_from_savings > 0.0 {
        let to_savings: f64 = debits.iter().filter(|t| crate::engine::is_internal(&t.description)).map(|t| t.amount).sum();
        net_saved = (to_savings - back_from_savings).max(0.0);
        debits.retain(|t| !crate::engine::is_internal(&t.description));
        credits.retain(|t| !crate::engine::is_internal(&t.description));
    }
    if debits.is_empty() || debits.len() + credits.len() < 5 {
        return None;
    }

    let out: f64 = debits.iter().map(|t| t.amount).sum::<f64>() + net_saved;
    let inflow: f64 = credits.iter().map(|t| t.amount).sum();

    let dates: Vec<NaiveDate> = doc.txns.iter().filter_map(|t| t.date).collect();
    let period = match (dates.iter().min(), dates.iter().max()) {
        (Some(lo), Some(hi)) => Some((*lo, *hi, (*hi - *lo).num_days() + 1)),
        _ => None,
    };
    let days = period.map(|p| p.2).unwrap_or(0);

    // ---- who the money went to, and what it was for ----
    let mut spend: HashMap<String, Agg> = HashMap::new();
    let mut cats: HashMap<&'static str, (&'static CatDef, f64, usize)> = HashMap::new();
    let mut people: HashSet<String> = HashSet::new();
    let mut biggest_out: Option<(f64, String, Option<NaiveDate>)> = None;
    let mut by_day: BTreeMap<NaiveDate, (f64, usize)> = BTreeMap::new();
    let mut weekday = [0f64; 7];
    let mut buckets = [0usize; 4];
    let mut timed = 0usize;
    let mut distinct_times: HashSet<(u32, u32)> = HashSet::new();

    for t in &debits {
        let lower = t.description.to_lowercase();
        let cat = category(&lower);
        let e = cats.entry(cat.key).or_insert((cat, 0.0, 0));
        e.1 += t.amount;
        e.2 += 1;

        let (mut name, directed) = counterparty(&t.description, &lower);
        match cat.key {
            "cash" => name = "Cash withdrawals".into(),
            "fees" => name = "Bank charges".into(),
            "savings" => name = "Savings".into(),
            _ => {}
        }
        if cat.key == "people" && directed {
            people.insert(name.to_lowercase());
        }
        // Moving money into your own savings is not a spend, so it stays out of the ranking.
        if cat.key != "savings" {
            let a = spend.entry(name.to_lowercase()).or_default();
            if a.name.is_empty() {
                a.name = name.clone();
            }
            a.total += t.amount;
            a.count += 1;
            if biggest_out.as_ref().map_or(true, |b| t.amount > b.0) {
                biggest_out = Some((t.amount, name, t.date));
            }
        }
        if let Some(d) = t.date {
            let e = by_day.entry(d).or_insert((0.0, 0));
            e.0 += t.amount;
            e.1 += 1;
            weekday[d.weekday().num_days_from_monday() as usize] += t.amount;
        }
        if let Some(tm) = t.time {
            timed += 1;
            distinct_times.insert((tm.hour(), tm.minute()));
            let b = match tm.hour() {
                5..=11 => 0,
                12..=16 => 1,
                17..=21 => 2,
                _ => 3,
            };
            buckets[b] += 1;
        }
    }

    if net_saved > 0.0 {
        let def = CATS.iter().find(|c| c.key == "savings").expect("savings category");
        let e = cats.entry(def.key).or_insert((def, 0.0, 0));
        e.1 += net_saved;
        e.2 += 1;
    }

    // ---- who paid in ----
    let mut senders: HashMap<String, Agg> = HashMap::new();
    let mut biggest_in: Option<(f64, String, Option<NaiveDate>)> = None;
    for t in &credits {
        let lower = t.description.to_lowercase();
        let (name, _) = counterparty(&t.description, &lower);
        let a = senders.entry(name.to_lowercase()).or_default();
        if a.name.is_empty() {
            a.name = name.clone();
        }
        a.total += t.amount;
        a.count += 1;
        if biggest_in.as_ref().map_or(true, |b| t.amount > b.0) {
            biggest_in = Some((t.amount, name, t.date));
        }
    }

    // ---- months ----
    let mut by_month: BTreeMap<(i32, u32), (f64, f64)> = BTreeMap::new();
    for t in debits.iter().chain(credits.iter()) {
        if let Some(d) = t.date {
            let e = by_month.entry((d.year(), d.month())).or_insert((0.0, 0.0));
            if t.direction == Direction::Debit {
                e.0 += t.amount;
            } else {
                e.1 += t.amount;
            }
        }
    }
    let many_years = by_month.keys().map(|k| k.0).collect::<HashSet<_>>().len() > 1;
    let skip = by_month.len().saturating_sub(12);
    let months: Vec<Month> = by_month
        .iter()
        .skip(skip)
        .map(|(&(y, m), &(o, i))| Month {
            ym: format!("{y}-{m:02}"),
            label: if many_years {
                format!("{} {:02}", MONTHS[(m - 1) as usize], y % 100)
            } else {
                MONTHS[(m - 1) as usize].to_string()
            },
            out: round2(o),
            inflow: round2(i),
        })
        .collect();
    let biggest_month = if months.len() >= 2 {
        months
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.out.partial_cmp(&b.1.out).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(i, _)| i)
    } else {
        None
    };

    // ---- rhythm ----
    let dated_out: f64 = weekday.iter().sum();
    let weekday_out = if days >= 14 && dated_out > 0.0 {
        let top = (0..7).max_by(|&a, &b| weekday[a].partial_cmp(&weekday[b]).unwrap()).unwrap_or(0);
        Some(Weekday { top, share: share(weekday[top], dated_out), totals: weekday.map(round2) })
    } else {
        None
    };
    let has_times = timed >= 8 && timed * 10 >= debits.len() * 6 && distinct_times.len() > 2;
    let time = if has_times {
        let shares = buckets.map(|c| share(c as f64, timed as f64));
        let top = (0..4).max_by_key(|&i| buckets[i]).unwrap_or(0);
        Some(TimeOfDay {
            top: ["morning", "afternoon", "evening", "night"][top],
            top_share: shares[top],
            night_share: shares[3],
            shares,
        })
    } else {
        None
    };
    let biggest_day = if by_day.len() >= 5 {
        by_day
            .iter()
            .max_by(|a, b| a.1 .0.partial_cmp(&b.1 .0).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(d, (o, c))| Day { date: d.to_string(), out: round2(*o), count: *c })
    } else {
        None
    };

    // ---- categories ----
    let cat_share = |key: &str| cats.get(key).map(|c| c.1 / out.max(0.01)).unwrap_or(0.0);
    let (bet, food, saved) = (cat_share("betting"), cat_share("food"), cat_share("savings"));
    let mut categories: Vec<Cat> = cats
        .values()
        .map(|(def, total, count)| Cat {
            key: def.key,
            label: def.label,
            total: round2(*total),
            share: share(*total, out),
            count: *count,
        })
        .collect();
    categories.sort_by(|a, b| b.total.partial_cmp(&a.total).unwrap_or(std::cmp::Ordering::Equal).then(a.key.cmp(b.key)));

    // ---- persona ----
    let pct = |f: f64| (f * 100.0).round() as i64;
    let net = inflow - out;
    let night = time.as_ref().map(|t| t.night_share).unwrap_or(0.0);
    let persona = if bet >= 0.10 {
        Persona {
            key: "optimist",
            title: "The Optimist",
            line: format!("{}% of what you spent went on bets. Hope is a strategy, apparently.", pct(bet)),
        }
    } else if food >= 0.20 {
        Persona {
            key: "foodie",
            title: "The Foodie",
            line: format!("{}% of your money went on food. No regrets, only receipts.", pct(food)),
        }
    } else if saved >= 0.15 {
        Persona {
            key: "saver",
            title: "The Saver",
            line: format!("{}% of your money out went straight into savings. Future you says thanks.", pct(saved)),
        }
    } else if people.len() >= 15 {
        Persona {
            key: "connector",
            title: "The Connector",
            line: format!("You sent money to {} different people. Everybody's plug.", people.len()),
        }
    } else if night >= 0.30 {
        Persona {
            key: "nightowl",
            title: "The Night Owl",
            line: format!("{}% of your payments happened after 10pm. The night shift never ends.", pct(night)),
        }
    } else if inflow > 0.0 && net >= inflow * 0.10 {
        Persona {
            key: "green",
            title: "In The Green",
            line: format!("More came in than went out. You kept {}% of everything you received.", pct(net / inflow)),
        }
    } else if out > inflow {
        Persona {
            key: "spender",
            title: "The Big Spender",
            line: "More went out than came in this period. Bold.".to_string(),
        }
    } else {
        Persona {
            key: "steady",
            title: "The Steady One",
            line: "Money in, money out, almost perfectly balanced.".to_string(),
        }
    };

    let single = |s: Option<(f64, String, Option<NaiveDate>)>| {
        s.map(|(amount, name, date)| Single { amount: round2(amount), name, date: date.map(|d| d.to_string()) })
    };

    Some(Wrapped {
        ok: true,
        currency: Cur { symbol: doc.currency.symbol.clone(), code: doc.currency.code.clone() },
        period: period.map(|(lo, hi, d)| Period { first: lo.to_string(), last: hi.to_string(), days: d }),
        counts: Counts { total: doc.txns.len(), debits: debits.len(), credits: credits.len() },
        totals: Totals {
            out: round2(out),
            inflow: round2(inflow),
            net: round2(net),
            avg_per_day_out: if days > 0 { round2(out / days as f64) } else { 0.0 },
        },
        active_days: by_day.len(),
        top_spend: ranked(spend, out, 5),
        top_senders: ranked(senders, inflow, 3),
        biggest_out: single(biggest_out),
        biggest_in: single(biggest_in),
        biggest_day,
        months,
        biggest_month,
        weekday: weekday_out,
        time,
        categories,
        people_paid: people.len(),
        persona,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(csv: &str) -> ParsedDoc {
        crate::engine::parse("wallet.csv", csv.as_bytes()).expect("parses")
    }

    const SAMPLE: &str = "Date,Description,Debit(₦),Credit(₦),Balance(₦)
2026-06-01,SALARY CREDIT FROM ACME LTD,,300000.00,300000.00
2026-06-03,\"Transfer to FOOD CONCEPTS PLC - SURULERE CHICKEN REPUBLIC | POS\",12000.00,,288000.00
2026-06-05,\"POS Chicken Republic LAG, YABA BRANCH | OPay\",8000.00,,280000.00
2026-06-08,Transfer to TUNDE ADEWALE | OPay | 8030000003,15000.00,,265000.00
2026-06-12,Betting | 8010000001 | SPORTYBET,5000.00,,260000.00
2026-06-20,Auto-save to Wallet Balance,90000.00,,170000.00
2026-07-01,SALARY CREDIT FROM ACME LTD,,300000.00,470000.00
2026-07-04,Transfer to NGOZI EZE | Access Bank | 0010000004,60000.00,,410000.00
2026-07-09,TV | dstv | DStv Confam_1 Month,11000.00,,399000.00
2026-07-15,Transfer from EMEKA OBI | Zenith Bank | 2010000006 | Lunch,,20000.00,419000.00
2026-07-18,Mobile Data | 8020000002 | DataMtn | 1GB Daily Plan,1500.00,,417500.00
2026-07-22,Transfer to TUNDE ADEWALE | OPay | 8030000003,5000.00,,412500.00
";

    #[test]
    fn totals_and_period() {
        let w = build(&doc(SAMPLE)).expect("enough data");
        assert_eq!(w.totals.out, 207500.0);
        assert_eq!(w.totals.inflow, 620000.0);
        assert_eq!(w.counts.debits, 9);
        assert_eq!(w.counts.credits, 3);
        let p = w.period.unwrap();
        assert_eq!((p.first.as_str(), p.last.as_str(), p.days), ("2026-06-01", "2026-07-22", 52));
        assert_eq!(w.currency.code, "NGN");
    }

    #[test]
    fn names_are_cleaned_and_grouped() {
        let w = build(&doc(SAMPLE)).unwrap();
        let names: Vec<&str> = w.top_spend.iter().map(|r| r.name.as_str()).collect();
        // Savings never ranks as a spend, both Chicken Republic spellings merge.
        assert_eq!(names, ["Ngozi Eze", "Chicken Republic", "Tunde Adewale", "DStv", "SportyBet"]);
        assert_eq!(w.top_spend[1].total, 20000.0);
        assert_eq!(w.top_spend[1].count, 2);
        assert_eq!(w.top_spend[2].count, 2);
        assert_eq!(w.top_senders[0].name, "Acme Ltd");
        assert_eq!(w.top_senders[1].name, "Emeka Obi");
        assert_eq!(w.biggest_out.as_ref().unwrap().name, "Ngozi Eze");
        assert_eq!(w.people_paid, 2);
    }

    #[test]
    fn categories_months_and_persona() {
        let w = build(&doc(SAMPLE)).unwrap();
        let get = |k: &str| w.categories.iter().find(|c| c.key == k).map(|c| c.total).unwrap_or(0.0);
        assert_eq!(get("savings"), 90000.0);
        assert_eq!(get("people"), 80000.0);
        assert_eq!(get("food"), 20000.0);
        assert_eq!(get("bills"), 11000.0);
        assert_eq!(get("betting"), 5000.0);
        assert_eq!(get("airtime"), 1500.0);
        assert_eq!(w.months.len(), 2);
        assert_eq!(w.months[0].label, "Jun");
        assert_eq!(w.months[0].out, 130000.0);
        assert_eq!(w.biggest_month, Some(0));
        // 90,000 of 207,500 out went to savings.
        assert_eq!(w.persona.key, "saver");
        assert!(w.time.is_none(), "no clock times in this statement");
    }

    #[test]
    fn uk_bank_wording() {
        let lower = |s: &str| s.to_lowercase();
        let name = |s: &str| counterparty(s, &lower(s)).0;
        assert_eq!(name("DD THAMES WATER"), "Thames Water");
        assert_eq!(name("CARD PAYMENT TO JOES CAFE,12.50 GBP"), "Joes Cafe");
        assert_eq!(name("TESCO STORES 3297"), "Tesco");
        assert_eq!(name("FPI J SMITH RENT"), "J Smith Rent");
        assert_eq!(name("AMZN MKTP UK*2X4"), "Amazon");
        assert_eq!(category("dd thames water").key, "bills");
        assert_eq!(category("global trading ltd").key, "other");
        assert_eq!(category("uber eats london").key, "food");
        assert_eq!(category("uber trip").key, "transport");
    }

    #[test]
    fn too_little_data_is_declined() {
        let csv = "Date,Description,Debit,Credit\n2026-06-01,Shop,10.00,\n2026-06-02,Pay,,20.00\n";
        assert!(build(&doc(csv)).is_none());
    }
}
