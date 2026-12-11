// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! The waitlist: a public page where anybody with a sign-in account asks to be
//! invited to Vitruvian Desktop Relay, says which AI app they use and what
//! for, and can take themselves off again.
//!
//! Signing in is the dashboard's flow with its own client, project and
//! organisation (see [`Flow`]); the token it returns is checked by
//! [`App::waitlist_verifier`], which accepts nobody's token but the
//! waitlist client's. A sign-in joins the list and starts a waitlist session
//! in [`Dashboard::waitlist_sessions`], which no dashboard page accepts and a
//! flood of sign-ups cannot push a dashboard session out of. While the
//! waitlist is off, every route here answers like a path that does not exist.
//!
//! What a person writes (`ai_app`, `use_case`) is theirs: it is shown back
//! only to them (escaped), and never logged.

use std::sync::Arc;

use super::session::{WAITLIST_AUTH_COOKIE, WAITLIST_SESSION_COOKIE};
use super::*;
use crate::config::Waitlist;

/// The answers to "Which AI app do you use most?": the value a form sends
/// and the words a person sees. An empty value means not answered.
pub(super) const AI_APPS: [(&str, &str); 4] = [
    ("claude", "Claude"),
    ("chatgpt", "ChatGPT"),
    ("gemini", "Gemini"),
    ("other", "Other"),
];

/// The most characters of "What would you use it for?" that are kept.
pub(super) const USE_CASE_MAX: usize = 500;

/// Largest form the waitlist reads. 500 characters can be 2 000 bytes, and a
/// form sends each byte as three (`%C3%A9`); the rest is room for the token
/// and a person who pastes more than fits (it is cut, not refused).
const MAX_WAITLIST_FORM_BYTES: usize = 16 * 1024;

/// The waitlist's settings and checker, or `None` while it is off.
fn enabled(app: &App) -> Option<(&Waitlist, Arc<Verifier>)> {
    Some((
        app.settings.waitlist.as_ref()?,
        app.waitlist_verifier.get()?.clone(),
    ))
}

fn flow(app: &App, w: &Waitlist) -> Flow {
    Flow {
        log: "waitlist",
        waitlist: true,
        client_id: w.client_id.clone(),
        redirect_uri: app.settings.waitlist_callback_url(),
        // The project's audience scope puts the project in the token's
        // audience; the organisation scope signs people up in the waitlist's
        // own organisation rather than the invited people's.
        scope: format!(
            "openid {} urn:zitadel:iam:org:id:{}",
            audience_scope_for(&w.project_id),
            w.org_id
        ),
        pkce_cookie: WAITLIST_AUTH_COOKIE,
        clear_pkce_cookie: session::clear_waitlist_auth_cookie,
        auth_route: "waitlist_callback",
        start_again: ("/waitlist", "Try again"),
        // The waitlist's checker wants no role, so this is never said; if it
        // ever is, it is the same as any other refusal.
        uninvited: (
            "Vitruvian Desktop Relay could not accept that sign-in. Start again.",
            ("/waitlist", "Try again"),
        ),
        refused: "Vitruvian Desktop Relay could not accept that sign-in. Start again.",
    }
}

fn session_id(req: &Request<Incoming>) -> Option<&str> {
    request_cookie(req, WAITLIST_SESSION_COOKIE)
}

fn session_of(app: &App, req: &Request<Incoming>) -> Option<SessionView> {
    app.dashboard
        .waitlist_sessions
        .get(session_id(req)?, (app.timing.clock)())
}

fn back_to_the_list() -> (&'static str, &'static str) {
    ("/waitlist", "Back to the waitlist")
}

fn store_down(app: &App, e: &StoreError) -> Response<Body> {
    app.log("waitlist_store_failed", json!({"error": e.to_string()}));
    say_waitlist(
        app,
        StatusCode::SERVICE_UNAVAILABLE,
        "Vitruvian Desktop Relay is having trouble",
        UNAVAILABLE_MESSAGE,
        ("/waitlist", "Try again"),
    )
}

/// Sends the browser to the identity service to sign in.
fn start_sign_in(app: &App, w: &Waitlist) -> Response<Body> {
    let pkce = Pkce::new();
    with_cookie(
        redirect(&flow(app, w).authorize_url(app, &pkce)),
        &session::waitlist_auth_cookie(&pkce, secure_cookies(app)),
    )
}

/// The waitlist session in `req` ends, and so does the page it was on: the
/// person is not on the list (they left, perhaps in another browser, or their
/// entry aged out), and being in a page is not asking to join. Signing in
/// again is.
fn session_over(app: &App, req_session: Option<&str>, to: Response<Body>) -> Response<Body> {
    if let Some(id) = req_session {
        app.dashboard.waitlist_sessions.end(id);
    }
    with_cookie(
        to,
        &session::clear_waitlist_session_cookie(secure_cookies(app)),
    )
}

/// `GET /waitlist`: the page for a person who is signed in, else the start of
/// signing in.
pub(super) async fn home(app: &Arc<App>, req: &Request<Incoming>) -> Response<Body> {
    let Some((w, _)) = enabled(app) else {
        return crate::http::not_found();
    };
    let Some(session) = session_of(app, req) else {
        return start_sign_in(app, w);
    };
    match app.store.waitlist_entry(&session.subject).await {
        Ok(Some(entry)) => {
            let saved = query_param(req.uri().query(), "saved").is_some();
            html(
                StatusCode::OK,
                pages::waitlist_page(ctx(app, Some(&session)), &entry, saved),
            )
        }
        Ok(None) => session_over(app, session_id(req), start_sign_in(app, w)),
        Err(e) => store_down(app, &e),
    }
}

/// `GET /waitlist/callback`: back from the identity service. A good sign-in
/// puts the person on the list (or finds them there) and starts a session.
pub(super) async fn callback(app: &Arc<App>, req: &Request<Incoming>) -> Response<Body> {
    let Some((w, verifier)) = enabled(app) else {
        return crate::http::not_found();
    };
    let flow = flow(app, w);
    let (caller, token_exp) = match finish_sign_in(app, req, &flow, verifier).await {
        Ok(done) => done,
        Err(page) => return *page,
    };
    let secure = secure_cookies(app);
    if let Err(e) = app.store.join_waitlist(&caller.subject, now(app)).await {
        return with_cookie(
            store_down(app, &e),
            &session::clear_waitlist_auth_cookie(secure),
        );
    }
    let id =
        app.dashboard
            .waitlist_sessions
            .start(&caller.subject, (app.timing.clock)(), token_exp);
    app.log("waitlist_signin", json!({}));
    with_cookie(
        with_cookie(
            redirect("/waitlist"),
            &session::waitlist_session_cookie(&id, secure),
        ),
        &session::clear_waitlist_auth_cookie(secure),
    )
}

/// What a form post to the waitlist must be: from the relay's own origin and
/// carrying the session's form token. `403` otherwise.
async fn checked(
    app: &App,
    req: Request<Incoming>,
    session: &SessionView,
) -> Result<HashMap<String, String>, Box<Response<Body>>> {
    checked_form_with(
        app,
        req,
        &FormRules {
            csrf: &session.csrf,
            max_bytes: MAX_WAITLIST_FORM_BYTES,
            log_event: "waitlist_post_refused",
        },
        || {
            say_waitlist(
                app,
                StatusCode::FORBIDDEN,
                "That did not work",
                "Vitruvian Desktop Relay could not tell that this request came from its own page. Go back, reload the page and try again.",
                back_to_the_list(),
            )
        },
    )
    .await
}

/// The app chosen in the form: `Ok(None)` for none, `Err` for one that is
/// not on the list.
fn clean_ai_app(raw: Option<&str>) -> Result<Option<&'static str>, ()> {
    let raw = raw.map_or("", str::trim);
    if raw.is_empty() {
        return Ok(None);
    }
    AI_APPS
        .iter()
        .find(|(value, _)| *value == raw)
        .map(|(value, _)| Some(*value))
        .ok_or(())
}

/// What a person wrote for "What would you use it for?": trimmed, cut to
/// [`USE_CASE_MAX`] characters (not bytes), `None` if nothing is left. A NUL
/// is dropped: the database cannot hold one.
fn clean_use_case(raw: Option<&str>) -> Option<String> {
    let cut: String = raw
        .unwrap_or("")
        .trim()
        .chars()
        .filter(|c| *c != '\0')
        .take(USE_CASE_MAX)
        .collect();
    let cut = cut.trim_end();
    (!cut.is_empty()).then(|| cut.to_string())
}

/// `POST /waitlist`: replaces the person's answers.
pub(super) async fn save(app: &Arc<App>, req: Request<Incoming>) -> Response<Body> {
    if enabled(app).is_none() {
        return crate::http::not_found();
    }
    let Some(session) = session_of(app, &req) else {
        return redirect("/waitlist");
    };
    let id = session_id(&req).map(String::from);
    let form = match checked(app, req, &session).await {
        Ok(f) => f,
        Err(resp) => return *resp,
    };
    let Ok(ai_app) = clean_ai_app(form.get("ai_app").map(String::as_str)) else {
        app.log("waitlist_answers_refused", json!({"why": "ai_app"}));
        return say_waitlist(
            app,
            StatusCode::BAD_REQUEST,
            "That choice is not one we offer",
            "Pick one of the apps in the list, or leave it empty. Nothing was saved.",
            back_to_the_list(),
        );
    };
    let use_case = clean_use_case(form.get("use_case").map(String::as_str));
    let saved = app
        .store
        .save_waitlist_answers(&session.subject, ai_app, use_case.as_deref(), now(app))
        .await;
    match saved {
        Ok(true) => redirect("/waitlist?saved=1"),
        // Not on the list any more: see `session_over`.
        Ok(false) => session_over(app, id.as_deref(), redirect("/waitlist")),
        Err(e) => store_down(app, &e),
    }
}

/// `POST /waitlist/remove`: takes the person off the list, answers and all,
/// and ends their session. Signing in again later starts fresh.
pub(super) async fn leave(app: &Arc<App>, req: Request<Incoming>) -> Response<Body> {
    if enabled(app).is_none() {
        return crate::http::not_found();
    }
    let Some(session) = session_of(app, &req) else {
        return redirect("/waitlist");
    };
    let id = session_id(&req).map(String::from);
    if let Err(resp) = checked(app, req, &session).await {
        return *resp;
    }
    match app.store.leave_waitlist(&session.subject).await {
        Ok(_) => {
            app.log("waitlist_left", json!({}));
            session_over(
                app,
                id.as_deref(),
                html(StatusCode::OK, pages::left_waitlist_page(ctx(app, None))),
            )
        }
        Err(e) => store_down(app, &e),
    }
}

/// `GET /admin/waitlist`: who is waiting, for the people named in
/// `ADMIN_SUBJECTS`. To anybody else it is a path that does not exist (so the
/// page's existence is not told), except that a person who is not signed in to
/// the dashboard is sent to sign in, like on any other dashboard page. This
/// is a dashboard page: a dashboard session, the dashboard's footer.
pub(super) async fn admin(app: &Arc<App>, req: &Request<Incoming>) -> Response<Body> {
    if enabled(app).is_none() {
        return crate::http::not_found();
    }
    // The dashboard's session, not the waitlist's (this module's own
    // `session_of`).
    let Some(session) = super::session_of(app, req) else {
        return redirect("/");
    };
    if !app.settings.admin_subjects.contains(&session.subject) {
        return crate::http::not_found();
    }
    match app.store.waitlist_entries().await {
        Ok(entries) => html(
            StatusCode::OK,
            pages::admin_waitlist_page(ctx(app, Some(&session)), &entries),
        ),
        Err(e) => super::store_down(app, &session, &e),
    }
}
