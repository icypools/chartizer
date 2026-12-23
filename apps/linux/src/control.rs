//! AI control is the core's (chartizer-ffi serve.rs, agent.rs): the server, the tools, what they do and the steps to undo.
//! What needs a native window or dialog comes with its news (app.rs `take`) and is done here.

use crate::widgets::text;
use crate::{w, windows, Ui};
use adw::prelude::*;
use gtk::glib;
use serde_json::{json, Value};

pub fn run(ask: &Value) {
    let ask = ask.clone();
    glib::spawn_future_local(async move {
        let mut done = match windows::find(text(&ask, "window")).or_else(windows::front) {
            Some(ui) => show(&ui, &ask).await,
            None => json!({"error": w("appNotReady")}),
        };
        (done["fn"], done["id"]) = (json!("controlDone"), ask["id"].clone());
        chartizer_ffi::call(&done);
    });
}

async fn show(ui: &std::rc::Rc<Ui>, ask: &Value) -> Value {
    let args = &ask["args"];
    match text(ask, "command") {
        "screenshot" => {
            return match crate::hooks::capture(&ui.window).await {
                Ok(png) => json!({"result": {"image_png_base64": glib::base64_encode(&png.save_to_png_bytes()).as_str()}}),
                Err(_) => json!({"error": w("noWindowToCapture")}),
            };
        }
        "open_settings" if args["close"] == true => _ = crate::prefs::opened().map(|d| d.close()),
        "open_settings" => _ = crate::prefs::open(ui),
        "open_panel" if args["panel"] == "none" => close_dialogs(ui),
        "open_panel" => ui.open(text(args, "panel"), &json!({"name": args["query"]})),
        // (An open one follows what the command changed.)
        _ if ask["open"] == true && ui.window.visible_dialog().is_none() => ui.open(text(ask, "panel"), &json!({"builder": true})),
        _ => {}
    }
    json!({})
}

/// Every panel over this window, and Settings. (A closing one stays the visible one until its animation ends.)
fn close_dialogs(ui: &Ui) {
    let mut closed: Vec<adw::Dialog> = Vec::new();
    while let Some(d) = ui.window.visible_dialog().filter(|d| !closed.contains(d)) {
        d.force_close();
        closed.push(d);
    }
}
