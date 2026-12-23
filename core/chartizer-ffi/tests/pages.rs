//! What the core does for an app's pages once it holds the person's files: rows, lists, searches, desks, logos, the
//! brokers' prompt and the settings sync. One test: the state is the process's.

use base64::Engine;
use chartizer_ffi::call;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::{Duration, Instant};

struct App {
    /// Everything `wait` told, newest first for what has one value.
    rows: serde_json::Map<String, Value>,
    pages: Vec<String>,
    secrets: Vec<Value>,
    images: Vec<Value>,
    logos: Vec<String>,
    files: Vec<String>,
    brokers: Value,
    sync: Value,
}

fn texts(v: &Value) -> Vec<String> {
    chartizer_core::texts(v)
}

impl App {
    fn new() -> App {
        App { rows: Default::default(), pages: vec![], secrets: vec![], images: vec![], logos: vec![], files: vec![], brokers: Value::Null, sync: Value::Null }
    }
    fn take(&mut self, r: &Value) {
        for (k, x) in r["rows"].as_object().unwrap() {
            self.rows.insert(k.clone(), x.clone());
        }
        self.pages.extend(texts(&r["pages"]));
        self.logos.extend(texts(&r["logos"]));
        self.files.extend(texts(&r["files"]));
        self.secrets.extend(r["secrets"].as_array().cloned().unwrap_or_default());
        self.images.extend(r["images"].as_array().cloned().unwrap_or_default());
        if r["brokers"].is_object() {
            self.brokers = r["brokers"].clone();
        }
        if r["sync"].is_object() {
            self.sync = r["sync"].clone();
        }
    }
    /// Waits until `is` holds.
    fn until(&mut self, what: &str, mut is: impl FnMut(&App) -> bool) {
        let t = Instant::now();
        while !is(self) {
            assert!(t.elapsed() < Duration::from_secs(20), "no {what}");
            let r = call(&json!({"fn": "wait", "ms": 200}));
            self.take(&r);
        }
    }
    fn page(&mut self, name: &str) {
        self.until(name, |a| a.pages.iter().any(|p| p == name));
        self.pages.retain(|p| p != name);
    }
}

fn run(f: &str, mut v: Value) -> Value {
    v["fn"] = json!(f);
    let r = call(&v);
    assert!(r["error"].is_null(), "{f}: {r}");
    r
}

fn folder(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("chartizer-pages-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn an_app_only_asks_and_draws() {
    std::env::set_var("CHARTIZER_OFFLINE", "1");
    let (dir, cache, shared) = (folder("app"), folder("cache"), folder("shared"));
    // A logo kept before its discs were.
    std::fs::create_dir_all(cache.join("logos")).unwrap();
    std::fs::write(cache.join("logos/AAPL.png"), [7; 200]).unwrap();
    run("open", json!({"dir": dir, "cacheDir": cache, "demo": true, "syncDemo": true}));
    let win = run("windowOpen", json!({"symbol": "AAPL"}))["id"].as_str().unwrap().to_string();
    let symbol = |w: &str| run("windowView", json!({"window": w}))["charts"][0]["symbol"].as_str().unwrap().to_string();
    run("windowPlace", json!({"window": win, "front": true, "visible": true, "rows": true}));
    let mut app = App::new();
    app.take(&call(&json!({"fn": "wait", "ms": 200, "anew": true})));

    // The rows come ready to draw, once each.
    app.until("prices", |a| a.rows.get("^GSPC").or(a.rows.values().next()).is_some_and(|r| r["price"].is_string()));
    assert!(app.rows.values().all(|r| r["name"].is_string() || r["name"].is_null()));
    let again = call(&json!({"fn": "wait", "ms": 1}));
    assert!(again["quotes"].is_null() && again["rows"].as_object().unwrap().is_empty(), "{again}");

    // A list's menu: what an item does is done, on the lists and on the chart; a name is asked for first.
    let r = run("listRun", json!({"window": win, "id": "add:", "symbol": "INTC"}));
    assert_eq!((r["done"] == true, symbol(&win).as_str(), &r["edit"]), (true, "INTC", &Value::Null));
    app.until("the new row", |a| a.rows.contains_key("INTC") && a.files.iter().any(|f| f == "watchlists"));
    assert!(run("listRun", json!({"window": win, "id": "add:", "symbol": "INTC"}))["problem"].is_string());
    let ask = run("listRun", json!({"window": win, "id": "newList"}));
    assert!(ask["ask"]["title"].is_string() && ask["edit"].is_null());
    run("listRun", json!({"window": win, "id": "newList", "name": "Mine"}));
    assert!(std::fs::read_to_string(dir.join("watchlists.json")).unwrap().contains("Mine"));
    run("listRun", json!({"window": win, "id": "add:", "symbol": "MSFT"}));
    run("listRun", json!({"window": win, "id": "addSectionAbove", "symbol": "MSFT", "name": " Chips "}));
    assert_eq!(run("listRun", json!({"window": win, "id": "newList", "name": " "})), json!({}), "no name, no list");
    app.until("the row of the list picked", |a| a.rows.contains_key("MSFT"));
    let view = |p: &str| run("listView", json!({"platform": p}));
    let open = view("linux").to_string();
    run("listRun", json!({"window": win, "id": "toggle", "section": "CHIPS"}));
    assert_ne!(view("linux").to_string(), open, "folded");
    run("listRun", json!({"window": win, "id": "toggle", "section": "CHIPS"}));
    assert_eq!(view("linux").to_string(), open);
    run("listRun", json!({"window": win, "id": "flag:red", "symbol": "MSFT"}));
    assert!(run("flags", json!({}))["flags"]["MSFT"].is_object());
    run("windowDo", json!({"window": win, "op": "symbol", "symbol": "INTC"}));
    assert_eq!(run("listRun", json!({"window": win, "id": "nextSymbol"}))["row"], "MSFT");
    assert_eq!(symbol(&win), "MSFT", "the arrow keys go through the list");
    run("flush", json!({}));
    let undone = run("undo", json!({"window": win}));
    let lists = || std::fs::read_to_string(dir.join("watchlists.json")).unwrap();
    assert!(undone["window"] == json!(win) && !lists().contains("Mine"), "{undone}");
    run("undo", json!({"window": win, "redo": true}));
    assert!(lists().contains("Mine"));

    run("prefsEdit", json!({"set": {"flashTicks": false}}));
    run("reset", json!({"window": win}));
    assert_eq!(run("prefsValues", json!({"keys": ["flashTicks"]}))["flashTicks"], true);
    assert!(lists().contains("Mine"), "a reset leaves the lists");

    // A row's price before or after the session, a pick from the source menu that adds a row, and why a row has no price.
    run("streamInject", json!({"symbol": "MSFT", "price": 101.25, "previousClose": 100.0, "ext": 102.5, "extLabel": "post"}));
    app.until("the price after the session", |a| a.rows["MSFT"].to_string().contains("102.5"));
    run("feedPick", json!({"symbol": "NAS100", "id": "addRow:NQ1!"}));
    run("fredSetKey", json!({"key": null}));
    run("listRun", json!({"window": win, "id": "add:", "symbol": "FRED:UNRATE"}));
    app.until("the reason", |a| a.rows.contains_key("NQ1!") && a.rows.get("FRED:UNRATE").is_some_and(|r| r["ext"] == "FRED key needed"));

    // A search shows what is known, then the rest; Enter opens its first row.
    let first = run("searchView", json!({"q": "msft", "platform": "linux"}));
    assert!(first["note"].as_str().unwrap().starts_with("Search") && first["searching"] == true, "{}", first["note"]);
    app.page("search");
    let all = run("searchView", json!({"q": "msft", "platform": "linux"}));
    assert_ne!(first["note"], all["note"]);
    assert_eq!((&all["pick"], &run("searchChoice", json!({"q": "msft"}))["symbol"]), (&json!(0), &all["hits"][0]["symbol"]));
    // The arrow keys move the pick, which Enter takes; another text starts from the top. A field without text has none.
    let field = |more: Value| {
        let mut v = json!({"desk": "f", "q": "", "field": "panel"});
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        run("searchView", v)
    };
    let listed = field(json!({}));
    assert_eq!((&listed["pick"], &listed["note"]), (&json!(0), &json!("Mine")));
    assert_eq!(field(json!({"step": 1}))["pick"], 1);
    assert_eq!(run("searchChoice", json!({"desk": "f", "q": ""}))["symbol"], listed["hits"][1]["symbol"]);
    assert_eq!(field(json!({"step": -1}))["pick"], 0);
    assert_eq!(field(json!({"step": -1}))["pick"], 0);
    assert_eq!(field(json!({"row": listed["hits"][1]["symbol"]}))["pick"], 1);
    assert_eq!(field(json!({"q": "msft"}))["pick"], 0);
    // A compare the chart refuses leaves the search open.
    let r = run("listRun", json!({"window": win, "id": "compare", "symbol": symbol(&win)}));
    assert!(r["problem"].is_string() && r["done"].is_null(), "{r}");

    // The desks load by themselves.
    let o = run("optionsDo", json!({"desk": win, "op": "open", "symbol": "SPY", "demo": true}));
    assert_eq!(o["load"], true);
    // (A file it reads tells it too.)
    app.until("the chain", |a| a.pages.contains(&format!("options/{win}")) && run("optionsDo", json!({"desk": win}))["load"] != true);
    let p = run("portfolioDo", json!({"desk": win, "op": "open", "symbol": ""}));
    assert!(p["file"].is_null());
    run("portfolioDo", json!({"desk": win, "op": "set", "name": "Sixty Forty"}));
    let on = run("portfolioDo", json!({"desk": win, "op": "chart"}));
    assert!(on["chart"].is_null() && on["open"].as_str().is_some_and(|s| s.starts_with("PF:")), "{on}");
    assert!(symbol(&win).starts_with("PF:"));
    let s = run("screenerDo", json!({"desk": win, "op": "open", "demo": true}));
    assert_eq!(s["load"], true);
    app.page(&format!("screener/{win}"));

    // Financials and the curve remember their choices.
    run("finView", json!({"symbol": "AAPL", "tab": "dividends"}));
    // (A card of another tab doesn't open it.)
    run("finCard", json!({"symbol": "AAPL", "card": "eps"}));
    assert_eq!(run("finView", json!({"symbol": "AAPL"}))["tab"], "dividends");
    let lit = |v: &Value| v["overlays"].to_string();
    let c = run("curveView", json!({"symbol": "CL=F", "w": 600.0, "h": 300.0}));
    run("curveToggle", json!({"id": "1W"}));
    let prefs = || std::fs::read_to_string(dir.join("prefs.json")).unwrap_or_default();
    assert!(prefs().contains("curve.overlays"), "{}", prefs());
    assert_ne!(lit(&run("curveView", json!({"symbol": "CL=F", "w": 600.0, "h": 300.0}))), lit(&c));

    // A chart's source and price by its id.
    run("windowDo", json!({"window": win, "op": "symbol", "symbol": "MSFT"}));
    let chart = run("windowView", json!({"window": win}))["charts"][0]["chart"].clone();
    app.until("a price", |_| run("chartQuote", json!({"chart": chart}))["price"].is_string());
    assert_eq!(run("chartSource", json!({"chart": chart}))["menu"], false);

    // A logo's image is the app's to decode, what is known of it the core's.
    assert_eq!(run("logo", json!({"symbol": "AAPL"}))["png"], Value::Null);
    app.until("an image", |a| a.images.iter().any(|i| i["key"] == "AAPL"));
    let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
    run("logoKeep", json!({"key": "AAPL", "png": b64(&[1, 2, 3]), "px": b64(&[255; 24 * 24 * 4])}));
    app.until("the logo", |a| a.logos.contains(&"AAPL".to_string()));
    let l = run("logo", json!({"symbol": "AAPL"}));
    assert_eq!(std::fs::read(l["png"].as_str().unwrap()).unwrap(), [1, 2, 3]);
    assert!(l["light"].is_array() && l["dark"].is_array());

    // The brokers: a prompt comes by itself, a secret goes to the app's store alone, a refusal is said in its row.
    run("brokerLoad", json!({"fakeEnded": "etrade"}));
    app.until("a prompt", |a| a.brokers["prompt"]["broker"] == "etrade");
    let gone = run("brokerDo", json!({"broker": "etrade", "act": "disconnect"}));
    assert!(gone["saves"].is_null());
    app.until("the secret", |a| a.secrets.iter().any(|s| s["account"] == "broker.etrade" && s["secret"].is_null()));
    app.until("no prompt", |a| a.brokers["prompt"].is_null());
    run("secretFailed", json!({"account": "broker.etrade", "reason": "locked"}));
    app.page("sources");
    let row = |r: Value| r["sources"].as_array().unwrap().iter().find(|r| r["id"] == "etrade").unwrap()["step"]["message"].as_str().unwrap_or("").to_string();
    assert!(row(run("brokerList", json!({}))).ends_with("locked"));

    // A folder is synced here, at once when it is picked.
    run("syncSet", json!({"enabled": true, "folder": shared}));
    app.until("the folder's files", |_| shared.join("watchlists.json").exists() && run("syncStatus", json!({}))["state"] == "idle");
    let there = std::fs::read_to_string(shared.join("watchlists.json")).unwrap();
    assert!(there.contains("Mine"));
    assert_eq!(run("syncStatus", json!({}))["state"], "idle");
    // What another device saves there comes in, and is shown.
    app.files.clear();
    std::fs::write(shared.join("watchlists.json"), there.replace("Mine", "Ours")).unwrap();
    app.until("the other device's list", |a| a.files.iter().any(|f| f == "watchlists"));
    assert!(run("listView", json!({"platform": "linux"})).to_string().contains("Ours") || std::fs::read_to_string(dir.join("watchlists.json")).unwrap().contains("Ours"));

    // A place only the app reads: it is asked for the files, and writes what the core gives it.
    run("syncSet", json!({"folder": "content://picked/tree"}));
    app.until("a read", |a| a.sync["read"] == "content://picked/tree" && a.sync["times"] == false);
    let r = run("syncNow", json!({"remote": {}}));
    assert!(r["writeRemote"].as_array().unwrap().iter().any(|w| w[0] == "watchlists.json" && w[1].as_str().unwrap().contains("Ours")));
    run("syncCommit", json!({}));
    app.page("sync");
    assert_eq!(run("syncStatus", json!({}))["state"], "idle");
    for d in [dir, cache, shared] {
        let _ = std::fs::remove_dir_all(d);
    }
}
