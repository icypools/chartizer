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
    match text(ask, "do") {
        "screenshot" => {
            return match crate::hooks::capture(&ui.window).await {
                Ok(png) => json!({"result": {"image_png_base64": glib::base64_encode(&png.save_to_png_bytes()).as_str()}}),
                Err(_) => json!({"error": w("noWindowToCapture")}),
            };
        }
        "close" => {
            if ask["page"].is_null() {
                close_dialogs(ui);
            }
            crate::prefs::opened().map(|d| d.close());
        }
        // (An open panel follows what the command changed.)
        _ if ask["over"] == false && ui.window.visible_dialog().is_some() => {}
        // One panel at a time: it takes the place of an open one.
        _ => {
            close_dialogs(ui);
            ui.open(text(ask, "page"), ask);
        }
    }
    json!({})
}

/// Every panel over this window. (A closing one stays the visible one until its animation ends.)
fn close_dialogs(ui: &Ui) {
    let mut closed: Vec<adw::Dialog> = Vec::new();
    while let Some(d) = ui.window.visible_dialog().filter(|d| !closed.contains(d)) {
        d.force_close();
        closed.push(d);
    }
}
