//! `window.open` popups of the store login window ("Continue with Google" and the like). A popup is
//! a real child window created as a related view of the window that opened it, so `window.opener`
//! and the cookie hand-off between the two keep working. It lives under the same rules as the login
//! window: no IPC, the same navigation policy, the same private store and user agent. See
//! src-tauri/README.md "Store login window".

use std::sync::Arc;

use tauri::webview::{NewWindowFeatures, NewWindowResponse};
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent, Wry};

use moth_core::login_window::{block_reason, classify_new_window, NavContext, is_popup_close, log_host, login_user_agent, popup_close_script, LoginNav};

use crate::store_login_window::{current_os, judge, label, off_loop, on_page, Session};

/// Answers one `window.open` request: a popup tied to its opener, or a refusal.
pub(crate) fn request(app: &AppHandle, session: &Arc<Session>, url: Url, features: NewWindowFeatures) -> NewWindowResponse<Wry> {
    let provider = session.provider;
    let host = log_host(&url);
    match classify_new_window(provider, &url, session.popup_labels().len()) {
        LoginNav::Allow => {
            session.note(&format!("popup requested: {host}"));
            create(app, session, features)
        }
        LoginNav::Code(_) | LoginNav::BadRedirect | LoginNav::Block => {
            let reason = if session.popup_labels().len() >= moth_core::login_window::MAX_POPUPS && classify_new_window(provider, &url, 0) == LoginNav::Allow { "too many popups" } else { block_reason(provider, &url, &NavContext::popup()) };
            session.note(&format!("popup denied: {host} ({reason})"));
            NewWindowResponse::Deny
        }
    }
}

fn create(app: &AppHandle, session: &Arc<Session>, features: NewWindowFeatures) -> NewWindowResponse<Wry> {
    let popup_label = session.add_popup();
    match build(app, session, features, &popup_label) {
        Ok(window) => {
            session.note("popup created");
            watch_popup(app, &window, session, popup_label);
            NewWindowResponse::Create { window }
        }
        Err(e) => {
            session.remove_popup(&popup_label);
            session.note(&format!("popup could not be created: {e}"));
            NewWindowResponse::Deny
        }
    }
}

fn blank() -> Result<Url, String> {
    Url::parse("about:blank").map_err(|e| e.to_string())
}

/// The popup starts on `about:blank`; the browser engine then loads the requested address into it.
fn build(app: &AppHandle, session: &Arc<Session>, features: NewWindowFeatures, popup_label: &str) -> Result<WebviewWindow, String> {
    let provider = session.provider;
    let opener = app.get_webview_window(&label(provider)).ok_or("the login window is gone")?;
    let (nav_app, nav_session, nav_label) = (app.clone(), session.clone(), popup_label.to_string());
    let (load_app, load_session) = (app.clone(), session.clone());
    let deny_session = session.clone();
    let placed = features.position().is_some();
    let mut builder = WebviewWindowBuilder::new(app, popup_label, WebviewUrl::External(blank()?))
        .title(format!("{} sign-in", provider.name()))
        .inner_size(480.0, 640.0)
        .resizable(true)
        .incognito(true)
        .user_agent(&login_user_agent(current_os()));
    builder = crate::platform::child_of(builder, &opener)?;
    if !placed {
        builder = crate::platform::centered(builder);
    }
    crate::platform::with_features(builder, features)
        .initialization_script(popup_close_script())
        .on_navigation(move |url| judge_popup(&nav_app, &nav_session, &nav_label, url))
        .on_new_window(move |url, _| {
            deny_session.note(&format!("popup from a popup denied: {}", log_host(&url)));
            NewWindowResponse::Deny
        })
        .on_page_load(move |_, payload| on_page(&load_app, &load_session, &payload, true))
        .build()
        .map_err(|e| e.to_string())
}

/// The popup's own navigations: its `window.close()` closes it, everything else is the login
/// window's policy.
fn judge_popup(app: &AppHandle, session: &Arc<Session>, popup_label: &str, url: &Url) -> bool {
    if is_popup_close(url) {
        session.note("popup closed itself");
        close(app, popup_label);
        return false;
    }
    judge(app, session, url, true)
}

fn close(app: &AppHandle, popup_label: &str) {
    if let Some(window) = app.get_webview_window(popup_label) {
        off_loop(move || {
            let _ = window.close();
        });
    }
}

/// When the popup goes away, forget it and hand focus back to the login window.
fn watch_popup(app: &AppHandle, window: &WebviewWindow, session: &Arc<Session>, popup_label: String) {
    let (app, session) = (app.clone(), session.clone());
    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::Destroyed) {
            session.remove_popup(&popup_label);
            session.note("popup closed");
            if let Some(opener) = app.get_webview_window(&label(session.provider)) {
                let _ = opener.set_focus();
            }
        }
    });
}
