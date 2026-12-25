//! What the library menu can do with a book. It depends on who asks.

use axum::{
    Extension, Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post},
};
use comieye_core::{settings::Command, trash};
use serde::Serialize;

use crate::{
    books::row,
    caller::Caller,
    commands,
    error::{ApiError, ApiResult, blocking},
    portal,
    server::Shared,
};

pub fn router() -> Router<Shared> {
    Router::new()
        .route("/actions", get(actions))
        .route("/books/{id}/trash", get(contents).post(discard))
        .route("/books/{id}/commands/{number}", post(run))
        .route("/books/{id}/open-with", post(open_with))
}

fn commands_for(caller: Caller, s: &Shared) -> Vec<Command> {
    match caller {
        Caller::Desktop => s.settings().commands.clone(),
        Caller::Web => vec![],
    }
}

fn may_discard(caller: Caller, s: &Shared) -> bool {
    match caller {
        Caller::Desktop => true,
        Caller::Web => s.settings().library.allow_delete_from_web,
    }
}

fn check_discard(caller: Caller, s: &Shared) -> ApiResult<()> {
    let refused = "Books cannot be moved to the trash from a browser. \
                   \"Settings\" in the desktop window can allow it.";
    if may_discard(caller, s) { Ok(()) } else { Err(ApiError(StatusCode::FORBIDDEN, refused.into())) }
}

#[derive(Serialize)]
struct Actions {
    trash: bool,
    open_with: bool,
    /// Names in the order of the settings file. A command is started by its place in this list.
    commands: Vec<String>,
}

async fn actions(State(s): State<Shared>, Extension(caller): Extension<Caller>) -> Json<Actions> {
    let commands = commands_for(caller, &s).into_iter().map(|c| c.name).collect();
    Json(Actions { trash: may_discard(caller, &s), open_with: caller == Caller::Desktop, commands })
}

async fn contents(
    State(s): State<Shared>,
    Extension(caller): Extension<Caller>,
    Path(id): Path<i64>,
) -> ApiResult<Json<trash::Contents>> {
    check_discard(caller, &s)?;
    blocking(move || Ok(Json(trash::contents(&s.db, id)?))).await
}

async fn discard(
    State(s): State<Shared>,
    Extension(caller): Extension<Caller>,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    check_discard(caller, &s)?;
    blocking(move || {
        let gone = trash::move_book(&s.db, id, &s.places.trash)?;
        s.scan.note_change();
        s.books.close(&gone);
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}

/// Ends when the user has chosen a program or closed the window.
async fn open_with(
    State(s): State<Shared>,
    Extension(caller): Extension<Caller>,
    Path(id): Path<i64>,
) -> ApiResult<StatusCode> {
    if caller != Caller::Desktop {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Only the desktop window can open other programs.".into(),
        ));
    }
    let book = blocking(move || row(&s.db, id)).await?;
    portal::open_with(&book.path).await.map_err(|e| {
        eprintln!("open with: {e:#}");
        ApiError(StatusCode::UNPROCESSABLE_ENTITY, e.to_string())
    })?;
    Ok(StatusCode::NO_CONTENT)
}

async fn run(
    State(s): State<Shared>,
    Extension(caller): Extension<Caller>,
    Path((id, number)): Path<(i64, usize)>,
) -> ApiResult<StatusCode> {
    if caller != Caller::Desktop {
        return Err(ApiError(StatusCode::FORBIDDEN, "Only the desktop window can run commands.".into()));
    }
    blocking(move || {
        let commands = commands_for(caller, &s);
        let command = commands
            .get(number)
            .ok_or(ApiError(StatusCode::NOT_FOUND, "There is no such command.".into()))?;
        commands::start(command, &row(&s.db, id)?).map_err(|e| {
            let text = format!("Cannot start {}. {e}", command.run[0]);
            ApiError(StatusCode::UNPROCESSABLE_ENTITY, text)
        })?;
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}

#[cfg(test)]
mod tests {
    use comieye_core::settings::Settings;
    use tempfile::TempDir;

    use super::*;
    use crate::{
        server::AppState,
        testing::{LONG, Server, WINDOW, data, desktop, wait_until, web},
    };

    /// A server with one book in a folder of its own, which is also the place of the trash.
    fn start(state: fn(&TempDir, Settings) -> AppState, allow_delete_from_web: bool) -> Server {
        let dir = data();
        let mut settings = Settings::default();
        settings.library.allow_delete_from_web = allow_delete_from_web;
        for (name, run) in [("Touch", ["/bin/touch", "{path}.touched"]), ("Wrong", ["/no/such/program", ""])]
        {
            settings.commands.push(Command { name: name.into(), run: run.map(String::from).into() });
        }
        let state = state(&dir, settings);
        let book = dir.path().join("book.zip");
        std::fs::write(&book, "not really a book").unwrap();
        assert_eq!(state.db.book_at(&book).unwrap(), 1);
        let listed = "INSERT INTO roots VALUES (1, '/books'); UPDATE books SET root_id = 1";
        state.db.write(|c| Ok(c.execute_batch(listed)?)).unwrap();
        Server::start(dir, state, LONG)
    }

    /// Status and body of the answer. The cookie means something only to the server of the window.
    fn ask(s: &Server, method: &str, path: &str) -> (u16, String) {
        let a = s.ask(method, &format!("/api{path}"), WINDOW, "");
        (a.status, a.body)
    }

    #[test]
    fn the_desktop_can_do_everything() {
        let s = start(desktop, false);
        let there_is = |name: &str| s.dir.path().join(name).exists();
        assert_eq!(
            ask(&s, "GET", "/actions"),
            (200, r#"{"trash":true,"open_with":true,"commands":["Touch","Wrong"]}"#.into())
        );
        assert_eq!(ask(&s, "POST", "/books/1/commands/0").0, 204);
        wait_until("the command has run", || there_is("book.zip.touched"));
        let (status, body) = ask(&s, "POST", "/books/1/commands/1");
        assert_eq!(status, 422);
        assert!(body.contains("/no/such/program"), "{body}");
        assert_eq!(ask(&s, "POST", "/books/1/commands/2").0, 404);
        assert_eq!(ask(&s, "POST", "/books/2/commands/0").0, 404);
        // For a book that exists, this would open a window on the desktop.
        assert_eq!(ask(&s, "POST", "/books/2/open-with").0, 404);

        let contents = r#"{"folder":false,"link":false,"books":0,"files":1}"#;
        assert_eq!(ask(&s, "GET", "/books/1/trash"), (200, contents.into()));
        assert_eq!(ask(&s, "POST", "/books/1/trash").0, 204);
        assert!(!there_is("book.zip"));
        assert!(there_is("Trash/files/book.zip"));
        assert_eq!(ask(&s, "POST", "/books/1/trash").0, 422);
    }

    #[test]
    fn a_browser_never_runs_commands_and_needs_permission_for_the_trash() {
        let refused = |why: &str| (403, serde_json::json!({ "error": why }).to_string());
        for allowed in [false, true] {
            let s = start(web, allowed);
            let there_is = |name: &str| s.dir.path().join(name).exists();
            let actions = format!(r#"{{"trash":{allowed},"open_with":false,"commands":[]}}"#);
            assert_eq!(ask(&s, "GET", "/actions"), (200, actions));
            for number in 0..3 {
                let why = "Only the desktop window can run commands.";
                assert_eq!(ask(&s, "POST", &format!("/books/1/commands/{number}")), refused(why));
            }
            let why = "Only the desktop window can open other programs.";
            assert_eq!(ask(&s, "POST", "/books/1/open-with"), refused(why));
            let trash = ["GET", "POST"].map(|method| ask(&s, method, "/books/1/trash"));
            if allowed {
                assert_eq!(trash.map(|a| a.0), [200, 204]);
            } else {
                let why = "Books cannot be moved to the trash from a browser. \
                           \"Settings\" in the desktop window can allow it.";
                assert_eq!(trash, [refused(why), refused(why)]);
            }
            assert_eq!(there_is("book.zip"), !allowed);
            assert_eq!(there_is("Trash/files/book.zip"), allowed);
            std::thread::sleep(std::time::Duration::from_millis(200));
            assert!(!there_is("book.zip.touched"));
        }
    }
}
