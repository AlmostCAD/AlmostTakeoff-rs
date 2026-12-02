//! AlmostTakeoff in the browser, for the AlmostCAD hub's AlmostTakeoff (Preview). Build: `trunk build --release` in
//! this directory. The page is `index.html?host=parent&control` in the hub's same-origin iframe:
//! - `?control` puts `window.almosttakeoff` on the page (`request(method, params)`, `execute(command, params)`,
//!   `commands()`, `docInspect()`): the window's control channel (`almosttakeoff_ui::control`, CONTROL.md);
//! - `?host=parent` (or `data-host="page"` on the canvas) is the Craft host bridge: `almosttakeoff:ready`,
//!   `almosttakeoff:dirty`, `almosttakeoff:save {name, bytes, saveAs}` (an export), `almosttakeoff:pick` (Open was
//!   pressed; `for: compare`, Compare With Earlier Set), `almosttakeoff:ocr {asks}` (pictures for OCR), `almosttakeoff:ai {ask}` (a question for the AI) and `almosttakeoff:send {to, sheet}` to the host, `almosttakeoff:open {name, bytes}` from it.
//!
//! There are no threads on the web: a set is read a few sheets a frame and its pages are drawn in the frame.

#[cfg(target_arch = "wasm32")]
fn main() {
    use almosttakeoff_ui::{install, ControlCall, TakeoffApp};
    use std::sync::Arc;

    let options = eframe::WebOptions { renderer: eframe::Renderer::Glow, ..Default::default() };
    wasm_bindgen_futures::spawn_local(async move {
        let Some(canvas) = app_canvas() else { return };
        let started = eframe::WebRunner::new()
            .start(
                canvas,
                options,
                Box::new(|cc| {
                    install(&cc.egui_ctx, Arc::new(craft::window::system::SystemWindows))?;
                    // no data folder on the web: the hub keeps the reviews beside the sets (save_review, open {review})
                    let mut app = TakeoffApp::new(&cc.egui_ctx, None);
                    let (calls, inbox) = std::sync::mpsc::channel::<ControlCall>();
                    app.attach_control(inbox);
                    if query_param("control").is_some() {
                        api::install(calls.clone(), cc.egui_ctx.clone());
                    }
                    if let Some(bridge) = app_canvas().as_ref().and_then(|c| craft_web_host::web::Host::connect("almosttakeoff", c)) {
                        let bridge = std::rc::Rc::new(bridge);
                        let (opens, opened) = std::sync::mpsc::channel();
                        app.attach_opens(opened);
                        let ctx = cc.egui_ctx.clone();
                        bridge.listen(move |m| {
                            if let craft_web_host::web::Message::Open { name, data: craft_web_host::web::FileData::Bytes(view) } = m {
                                let _ = opens.send((name, view.to_vec()));
                                ctx.request_repaint();
                            }
                        });
                        let dirty = bridge.clone();
                        app.on_dirty(Box::new(move |d| dirty.post_dirty(d)));
                        // an export goes to the host's Save box (almosttakeoff:save, saveAs: it always asks where)
                        let saves = bridge.clone();
                        app.on_export(Box::new(move |name, bytes| {
                            if let Err(e) = saves.post_save(name, &bytes, None, true) {
                                eframe::web_sys::console::error_1(&format!("AlmostTakeoff: the export was not handed to the host: {e}").into());
                            }
                        }));
                        // Open asks the host (almosttakeoff:pick): it picks a set with its own dialog and opens it with `open`
                        app.on_open(Box::new(ask_host_to_pick));
                        // Compare With Earlier Set asks the host too (almosttakeoff:pick for compare): it answers with `compare`
                        app.on_compare(Box::new(|| post_to_host("almosttakeoff:pick", &[("for", "compare")])));
                        // the hub keeps the export layouts (its template library): one saved or deleted goes there, and
                        // the host hands the list back with `layouts`
                        app.on_layouts(Box::new(|file, template| match template {
                            Some(t) => post_to_host("almosttakeoff:layout", &[("file", file), ("template", &t)]),
                            None => post_to_host("almosttakeoff:layout", &[("file", file)]),
                        }));
                        // (glyphs no font names in a set just opened: the hub learns them from the fonts on the PC)
                        app.on_fonts(Box::new(|set, glyphs| {
                            let list: Vec<serde_json::Value> = glyphs.into_iter().map(|(key, font)| serde_json::json!({ "key": key, "font": font })).collect();
                            post_to_host("almosttakeoff:fonts", &[("set", set), ("glyphs", &serde_json::Value::from(list).to_string())]);
                        }));
                        // (the hub keeps the glyph library: a character taught or forgotten goes there)
                        app.on_glyphs(Box::new(|key, ch| match ch {
                            Some(c) => post_to_host("almosttakeoff:glyphs", &[("key", key), ("char", c)]),
                            None => post_to_host("almosttakeoff:glyphs", &[("key", key)]),
                        }));
                        // Ask AI and AI Fill: every question goes to the host (almosttakeoff:ai, its JSON as `ask`), which asks
                        // LM Studio through the hub's own channel and answers with ai_answer (the words as they come: ai_chunk)
                        app.on_ai(Box::new(|q| post_to_host("almosttakeoff:ai", &[("ask", &q.to_string())])));
                        // OCR's pictures go to the host (almosttakeoff:ocr), used once it says it reads them (ocr_host)
                        app.on_ocr(Box::new(ask_host_to_read));
                        // Send to AlmostCAM: the host makes the job (the hub's own job maker) and sends it
                        app.on_send(Box::new(|to, what| {
                            let mut fields = vec![("to", to)];
                            fields.extend(what.iter().map(|(k, v)| (*k, v.as_str())));
                            post_to_host("almosttakeoff:send", &fields);
                        }));
                        let _ = bridge.post_ready(env!("CARGO_PKG_VERSION"), false);
                    }
                    Ok(Box::new(app))
                }),
            )
            .await;
        if let Err(e) = started {
            eframe::web_sys::console::error_1(&e);
        }
    });
}

/// `almosttakeoff:pick` to the host page (the same origin only): the person pressed Open.
#[cfg(target_arch = "wasm32")]
fn ask_host_to_pick() {
    post_to_host("almosttakeoff:pick", &[]);
}

/// A message `{type, ...fields}` to the host page (the same origin only).
#[cfg(target_arch = "wasm32")]
fn post_to_host(kind: &str, fields: &[(&str, &str)]) {
    let Some(window) = web_sys::window() else { return };
    let (Ok(Some(parent)), Ok(origin)) = (window.parent(), window.location().origin()) else { return };
    let message = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&message, &"type".into(), &kind.into());
    for (k, v) in fields {
        let _ = js_sys::Reflect::set(&message, &(*k).into(), &(*v).into());
    }
    let _ = parent.post_message(&message, &origin);
}

/// `almosttakeoff:ocr {asks: [{key, psm, pgm}]}` to the host page (the same origin only): the pictures OCR needs read,
/// each a PGM picture (an ArrayBuffer, handed over); the host answers with `ocr_answers`.
#[cfg(target_arch = "wasm32")]
fn ask_host_to_read(asks: Vec<almosttakeoff_pipeline::ocr::OcrAsk>) {
    let Some(window) = web_sys::window() else { return };
    let (Ok(Some(parent)), Ok(origin)) = (window.parent(), window.location().origin()) else { return };
    let list = js_sys::Array::new();
    let transfer = js_sys::Array::new();
    for a in asks {
        let buffer = js_sys::Uint8Array::from(a.pic.pgm().as_slice()).buffer();
        let one = js_sys::Object::new();
        let _ = js_sys::Reflect::set(&one, &"key".into(), &a.key.as_str().into());
        let _ = js_sys::Reflect::set(&one, &"psm".into(), &a.psm.into());
        let _ = js_sys::Reflect::set(&one, &"pgm".into(), &buffer);
        list.push(&one);
        transfer.push(&buffer);
    }
    let message = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&message, &"type".into(), &"almosttakeoff:ocr".into());
    let _ = js_sys::Reflect::set(&message, &"asks".into(), &list);
    if let Err(e) = parent.post_message_with_transfer(&message, &origin, &transfer) {
        eframe::web_sys::console::error_1(&e);
    }
}

#[cfg(target_arch = "wasm32")]
fn query_param(key: &str) -> Option<String> {
    let search = web_sys::window()?.location().search().ok()?;
    web_sys::UrlSearchParams::new_with_str(&search).ok()?.get(key)
}

/// The app's canvas, by the id index.html gives it.
#[cfg(target_arch = "wasm32")]
fn app_canvas() -> Option<web_sys::HtmlCanvasElement> {
    use eframe::wasm_bindgen::JsCast;
    web_sys::window()?.document()?.get_element_by_id("almosttakeoff").and_then(|e| e.dyn_into::<web_sys::HtmlCanvasElement>().ok())
}

/// `window.almosttakeoff`: the page command API (`craft-web-api`) over the window's control channel. Each call is
/// queued for the window, which answers it in its next frame; the promise resolves with the answer's `result` or
/// rejects with its `error`. `request` and `execute` are wrapped: a file's `bytes` given as an ArrayBuffer or a typed
/// array go to the window as they are (JSON would turn them into an object of numbers), and an answer that carries a
/// file as `base64` carries it as `data` (a Uint8Array) too, for the host's Save box.
#[cfg(target_arch = "wasm32")]
mod api {
    use almosttakeoff_ui::control::{from_base64, hand_over};
    use almosttakeoff_ui::ControlCall;
    use craft_web_api::methods::Methods;
    use craft_web_api::page::{PageApi, Request};
    use js_sys::{ArrayBuffer, Function, Object, Promise, Reflect, Uint8Array};
    use serde_json::{json, Value};
    use std::rc::Rc;
    use std::sync::mpsc::{Receiver, Sender, TryRecvError};
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::{JsCast, JsValue};
    use wasm_bindgen_futures::{future_to_promise, JsFuture};

    const APP: &str = "almosttakeoff";
    /// How often a waiting call looks for the window's answer, in milliseconds (about a frame).
    const POLL_MS: i32 = 16;

    fn methods() -> Methods {
        Methods { commands: Some("commands"), execute: Some("execute"), doc_inspect: Some("state"), ui_inspect: None, screenshot: None }
    }

    pub fn install(calls: Sender<ControlCall>, ctx: eframe::egui::Context) {
        let request: Request = Rc::new(move |method, params| {
            let (call, answer) = ControlCall::new(&method, params);
            let _ = calls.send(call);
            // the window answers in a frame: ask for one
            ctx.request_repaint();
            Box::pin(wait(answer))
        });
        let installed = Rc::new(PageApi::new(APP, methods(), request).with_timeout(120_000)).install().and_then(|()| wrap());
        if let Err(e) = installed {
            eframe::web_sys::console::warn_1(&format!("AlmostTakeoff: couldn't install window.{APP}: {e:?}").into());
        }
    }

    /// `request` and `execute` as the page API installed them, wrapped (see the module's note).
    fn wrap() -> Result<(), JsValue> {
        let api = Reflect::get(&js_sys::global(), &JsValue::from_str(APP))?;
        for name in ["request", "execute"] {
            let inner: Function = Reflect::get(&api, &JsValue::from_str(name))?.dyn_into()?;
            let intake = name == "request";
            let f = Closure::<dyn FnMut(JsValue, JsValue) -> Promise>::new(move |first: JsValue, params: JsValue| {
                let params = if intake { take_bytes(params) } else { params };
                let inner = inner.clone();
                future_to_promise(async move {
                    let p: Promise = inner.call2(&JsValue::NULL, &first, &params)?.dyn_into()?;
                    Ok(with_data(JsFuture::from(p).await?))
                })
            });
            Reflect::set(&api, &JsValue::from_str(name), &f.into_js_value())?;
        }
        Ok(())
    }

    /// params whose `bytes` is an ArrayBuffer or a typed array: the bytes handed to the window, the params copied with
    /// `handed` (the number `open` takes them by) in their place. Anything else as it is.
    fn take_bytes(params: JsValue) -> JsValue {
        if !params.is_object() {
            return params;
        }
        let Ok(bytes) = Reflect::get(&params, &JsValue::from_str("bytes")) else { return params };
        let view = if bytes.is_instance_of::<ArrayBuffer>() {
            Uint8Array::new(&bytes)
        } else if ArrayBuffer::is_view(&bytes) {
            let num = |k: &str| Reflect::get(&bytes, &JsValue::from_str(k)).ok().and_then(|v| v.as_f64()).unwrap_or(0.0) as u32;
            let Ok(buffer) = Reflect::get(&bytes, &JsValue::from_str("buffer")) else { return params };
            Uint8Array::new_with_byte_offset_and_length(&buffer, num("byteOffset"), num("byteLength"))
        } else {
            return params;
        };
        let handed = hand_over(view.to_vec());
        let copy = Object::assign(&Object::new(), params.unchecked_ref());
        let _ = Reflect::delete_property(&copy, &JsValue::from_str("bytes"));
        let _ = Reflect::set(&copy, &JsValue::from_str("handed"), &JsValue::from_f64(handed as f64));
        copy.into()
    }

    /// An answer that carries a file as `base64`: the file as `data` (a Uint8Array) too.
    fn with_data(answer: JsValue) -> JsValue {
        if answer.is_object() {
            if let Some(text) = Reflect::get(&answer, &JsValue::from_str("base64")).ok().and_then(|b| b.as_string()) {
                if let Ok(bytes) = from_base64(&text) {
                    let _ = Reflect::set(&answer, &JsValue::from_str("data"), &Uint8Array::from(bytes.as_slice()));
                }
            }
        }
        answer
    }

    async fn wait(answer: Receiver<Value>) -> Value {
        loop {
            match answer.try_recv() {
                Ok(a) => return a,
                Err(TryRecvError::Empty) => sleep(POLL_MS).await,
                Err(TryRecvError::Disconnected) => return json!({ "ok": false, "error": "the window dropped the call" }),
            }
        }
    }

    async fn sleep(ms: i32) {
        let promise = Promise::new(&mut |resolve, _| {
            if let Some(window) = web_sys::window() {
                let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms);
            }
        });
        let _ = JsFuture::from(promise).await;
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    eprintln!("almosttakeoff-web targets wasm32: run `trunk serve` or `trunk build --release` in apps/almosttakeoff-web");
}
