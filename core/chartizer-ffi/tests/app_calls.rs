//! Every command and function an app asks the core for by name exists there (the names are plain text in Swift, Kotlin,
//! C# and Rust, so nothing else would notice one that went away).

use std::path::Path;

fn sources(dir: &Path, ext: &[&str], out: &mut Vec<(String, String)>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if p.is_dir() {
            if !["target", "build", "bin", "obj", ".build", ".gradle", "Tests", "UITests"].contains(&name.as_str()) {
                sources(&p, ext, out);
            }
        } else if ext.iter().any(|x| name.ends_with(x)) {
            out.push((name, std::fs::read_to_string(&p).unwrap_or_default()));
        }
    }
}

/// The names right after `mark` in `text`.
fn after<'a>(text: &'a str, mark: &str) -> Vec<&'a str> {
    text.split(mark).skip(1).filter_map(|t| t.split('"').next()).filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '.')).collect()
}

/// The core's sources and the apps'.
fn both() -> (Vec<(String, String)>, Vec<(String, String)>) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let (mut core, mut apps) = (vec![], vec![]);
    for c in ["chartizer-core", "chartizer-ffi", "chartizer-data"] {
        sources(&root.join("core").join(c).join("src"), &[".rs"], &mut core);
    }
    for a in ["apple/Sources", "linux/src", "windows", "android/app/src"] {
        sources(&root.join("apps").join(a), &[".rs", ".swift", ".cs", ".kt"], &mut apps);
    }
    (core, apps)
}

/// Every word an app asks for has a text, and the core keeps none that nothing shows.
#[test]
fn the_words_are_those_shown() {
    let (core, apps) = both();
    let join = |s: &[(String, String)]| s.iter().map(|f| f.1.as_str()).collect::<String>();
    let (core, apps) = (join(&core), join(&apps));
    let table = chartizer_core::words::all("mac");
    let asked: Vec<&str> = [" w(\"", "(w(\"", "::w(\"", "W(\"", "{w(\"", "!w(\""].iter().flat_map(|m| after(&apps, m)).collect();
    assert!(asked.len() > 600, "only {} found: the apps' way of asking changed?", asked.len());
    let missing: Vec<&&str> = asked.iter().filter(|k| table[**k].is_null()).collect();
    assert!(missing.is_empty(), "no text for {missing:?}");
    let unused: Vec<&String> = table.as_object().unwrap().keys().filter(|k| {
        // (Once in the core is the text itself; the core's own uses of a page's words leave the page's name out.)
        let used = |k: &str| core.matches(&format!("\"{k}\"")).nth(1).is_some();
        !apps.contains(&format!("\"{k}\"")) && !used(k) && !k.split_once('.').is_some_and(|(_, own)| used(own))
    }).collect();
    assert!(unused.is_empty(), "nothing shows {unused:?}");
}

#[test]
fn the_core_has_what_the_apps_ask_for() {
    let (core, apps) = both();
    // A session's commands are in session.rs and what it hands on to (load.rs, pointer.rs, the C ABI's lib.rs); the
    // functions anywhere.
    let session: String = core.iter().filter(|c| c.0.starts_with("session") || ["pointer.rs", "load.rs", "lib.rs"].contains(&c.0.as_str())).map(|c| c.1.as_str()).collect();
    let core: String = core.iter().map(|c| c.1.as_str()).collect();
    let commands = [
        r#""cmd": ""#, r#"cmd = ""#, r#"["cmd"] = ""#, r#""cmd", ""#, r#" cmd(""#, r#".cmd(""#, r#"model.ask(""#, r#"model.edit(""#, r#"chartAsk(chart, ""#, r#"chartText(chart, ""#,
    ];
    let functions = [
        r#" ask(""#, r#""fn": ""#, r#"fn = ""#, r#"["fn"] = ""#, r#""fn", ""#, r#"RustCore.call(""#, r#"RustCore.answer(""#, r#"RustData.call(""#,
        r#"core(""#, r#"coreList(""#, r#"here(""#, r#"themeEdit(""#, r#"does(""#, r#"reads(""#,
        r#".answer(""#, r#".call(""#, r#".later(""#, r#"editList(""#, r#"editTimeframes(""#, r#"finView(""#, r#"sources(""#, r#"Desk(""#, r#"hemes.edit(""#, r#"lags.edit(""#, r#"flagEdit(""#,
        r#"Does(new { op = ""#, r#"Reads(new { op = ""#, r#"does(json!({"op": ""#, r#"reads(json!({"op": ""#, r#"["fn"]) = (json!(""#, r#"["fn"], args["op"]) = (json!(""#, r#"["fn"] = json!(""#,
    ];
    let mut n = 0;
    let mut missing: Vec<String> = vec![];
    for (file, text) in &apps {
        let asked = commands.iter().flat_map(|m| after(text, m)).map(|n| (n, &session));
        for (name, core) in asked.chain(functions.iter().flat_map(|m| after(text, m)).map(|n| (n, &core))) {
            n += 1;
            let q = format!("\"{name}\"");
            let known = [format!("{q} =>"), format!("{q} |"), format!("| {q}"), format!("== {q}"), format!("{q} if ")].iter().any(|k| core.contains(k));
            if !known {
                missing.push(format!("{file}: {name}"));
            }
        }
    }
    missing.sort();
    missing.dedup();
    assert!(n > 300, "only {n} calls found: the apps' way of asking changed?");
    assert!(missing.is_empty(), "the core has no: {missing:#?}");
}
