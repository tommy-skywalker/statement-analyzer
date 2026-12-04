//! Statements from banks outside the UK/Nigeria (all fictional, built inline).
use crate::engine::run;
use crate::model::AnalysisResult;

fn totals(r: &AnalysisResult) -> (f64, f64) {
    (r.debit.total, r.credit.total)
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.01
}

#[test]
fn us_dates_are_read_month_first() {
    let csv = "Date,Description,Amount,Balance\n\
        03/04/2026,PAYROLL ACME INC,2500.00,3100.00\n\
        03/09/2026,WHOLE FOODS MARKET,-84.20,3015.80\n\
        04/02/2026,RENT APT 4B,-1450.00,1565.80\n\
        05/20/2026,UBER TRIP,-23.40,1542.40\n";
    let r = run("us.csv", csv.as_bytes(), "");
    assert_eq!(r.summary.overall_first_date.as_deref(), Some("2026-03-04"));
    assert_eq!(r.summary.overall_last_date.as_deref(), Some("2026-05-20"));
    let (out, inn) = totals(&r);
    assert!(close(out, 1557.60) && close(inn, 2500.0), "{out} {inn}");
}

#[test]
fn ambiguous_us_dates_follow_chronology() {
    // Every date has both parts at 12 or under; only month-first keeps them in order.
    let csv = "Date,Description,Amount\n\
        01/05/2026,COFFEE,-4.50\n01/12/2026,BOOKS,-20.00\n02/03/2026,PAYROLL,1800.00\n02/10/2026,GAS,-35.00\n03/01/2026,RENT,-900.00\n";
    let r = run("us2.csv", csv.as_bytes(), "");
    assert_eq!(r.summary.overall_first_date.as_deref(), Some("2026-01-05"));
    assert_eq!(r.summary.overall_last_date.as_deref(), Some("2026-03-01"));
}

#[test]
fn day_first_statements_are_unchanged() {
    let csv = "Date,Narration,Debit,Credit,Balance\n\
        04/03/2026,MTN MOMO TRANSFER,250.00,,1750.00\n15/03/2026,SALARY,,3200.00,4950.00\n02/04/2026,SHOPRITE,186.40,,4763.60\n";
    let r = run("gh.csv", csv.as_bytes(), "");
    assert_eq!(r.summary.overall_first_date.as_deref(), Some("2026-03-04"));
    assert_eq!(r.summary.overall_last_date.as_deref(), Some("2026-04-02"));
}

const JP: &str = "日付,摘要,出金,入金,残高\n\
    2026/03/04,ファミリーマート,\"¥1,280\",,\"¥98,720\"\n\
    2026/03/10,給与 株式会社サンプル,,\"¥320,000\",\"¥418,720\"\n\
    2026/04/02,家賃,\"¥85,000\",,\"¥333,720\"\n\
    2026/04/15,JR東日本,\"¥2,450\",,\"¥331,270\"\n";

#[test]
fn japanese_headers_and_yen() {
    let r = run("jp.csv", JP.as_bytes(), "");
    assert_eq!(r.currency.code, "JPY");
    let (out, inn) = totals(&r);
    assert!(close(out, 88_730.0) && close(inn, 320_000.0), "out {out} in {inn}");
    assert_eq!((r.debit.count, r.credit.count), (3, 1));
}

#[test]
fn japanese_shift_jis_export() {
    let (bytes, _, _) = encoding_rs::SHIFT_JIS.encode(JP);
    let r = run("jp-sjis.csv", &bytes, "家賃");
    assert_eq!(r.summary.matched_transactions, 1, "warnings {:?}", r.warnings);
    assert!(close(r.debit.total, 85_000.0));
}

#[test]
fn german_semicolon_export() {
    let csv = "Buchungstag;Verwendungszweck;Betrag;Saldo\n\
        04.03.2026;REWE SAGT DANKE;-54,30;1.945,70\n10.03.2026;GEHALT MUSTER GMBH;2.850,00;4.795,70\n02.04.2026;MIETE;-1.100,00;3.695,70\n";
    let r = run("de.csv", csv.as_bytes(), "rewe");
    assert_eq!(r.summary.matched_transactions, 1);
    assert!(close(r.debit.total, 54.30));
}

#[test]
fn spanish_cargo_abono_columns() {
    let csv = "Fecha,Concepto,Cargo,Abono,Saldo\n\
        05/03/2026,MERCADONA,45.20,,954.80\n10/03/2026,NOMINA EMPRESA,,1900.00,2854.80\n";
    let r = run("es.csv", csv.as_bytes(), "");
    let (out, inn) = totals(&r);
    assert!(close(out, 45.20) && close(inn, 1900.0), "{out} {inn}");
}

#[test]
fn durations_never_overflow_a_month() {
    let csv = "Date,Description,Amount\n2026-07-01,A,-1.00\n2026-12-03,B,-1.00\n";
    let r = run("d.csv", csv.as_bytes(), "");
    let d = r.summary.overall_duration.as_ref().unwrap();
    assert_eq!(d.human, "5 months 2 days");
}
