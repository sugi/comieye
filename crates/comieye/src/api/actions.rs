//! What the library menu can do with a book. Browsers can do less than the desktop window.

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post},
};
use comieye_core::trash;
use serde::Serialize;

use crate::{
    books::row,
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

fn check_discard(s: &Shared) -> ApiResult<()> {
    if !s.settings().library.allow_delete_from_web {
        s.access.only_desktop(
            "Books cannot be moved to the trash from a browser. \
             \"Settings\" in the desktop window can allow it.",
        )?;
    }
    if !trash::AVAILABLE {
        let why = "comieye cannot use the trash of this system.";
        return Err(ApiError(StatusCode::NOT_IMPLEMENTED, why.into()));
    }
    Ok(())
}

#[derive(Serialize)]
struct Actions {
    trash: bool,
    open_with: bool,
    /// Names in the order of the settings file. A command is started by its place in this list.
    commands: Vec<String>,
}

async fn actions(State(s): State<Shared>) -> Json<Actions> {
    let desktop = s.access.is_desktop();
    let commands =
        if desktop { s.settings().commands.iter().map(|c| c.name.clone()).collect() } else { vec![] };
    Json(Actions { trash: check_discard(&s).is_ok(), open_with: desktop && portal::AVAILABLE, commands })
}

async fn contents(State(s): State<Shared>, Path(id): Path<i64>) -> ApiResult<Json<trash::Contents>> {
    check_discard(&s)?;
    blocking(move || Ok(Json(trash::contents(&s.db, id)?))).await
}

async fn discard(State(s): State<Shared>, Path(id): Path<i64>) -> ApiResult<StatusCode> {
    check_discard(&s)?;
    blocking(move || {
        let gone = trash::move_book(&s.db, id, &s.places.trash)?;
        s.scan.note_change();
        s.books.close(&gone);
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}

/// Ends when the user has chosen a program or closed the window.
async fn open_with(State(s): State<Shared>, Path(id): Path<i64>) -> ApiResult<StatusCode> {
    s.access.only_desktop("Only the desktop window can open other programs.")?;
    let book = blocking(move || row(&s.db, id)).await?;
    portal::open_with(&book.path).await.map_err(|e| {
        eprintln!("open with: {e:#}");
        ApiError(StatusCode::UNPROCESSABLE_ENTITY, e.to_string())
    })?;
    Ok(StatusCode::NO_CONTENT)
}

async fn run(State(s): State<Shared>, Path((id, number)): Path<(i64, usize)>) -> ApiResult<StatusCode> {
    s.access.only_desktop("Only the desktop window can run commands.")?;
    blocking(move || {
        let settings = s.settings();
        let command = settings
            .commands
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
    use comieye_core::settings::{Command, Settings};
    use tempfile::TempDir;

    use crate::{
        server::AppState,
        testing::{LONG, Server, WINDOW, data, desktop, wait_until, web},
    };

    /// The trash and the window for choosing a program are there on the same systems.
    const AVAILABLE: bool = cfg!(target_os = "linux");

    /// A server with one book in a folder of its own, which is also the place of the trash.
    fn start(state: fn(&TempDir, Settings) -> AppState, allow_delete_from_web: bool) -> Server {
        let dir = data();
        let mut settings = Settings::default();
        settings.library.allow_delete_from_web = allow_delete_from_web;
        for (name, run) in [("Touch", ["touch", "{path}.touched"]), ("Wrong", ["/no/such/program", ""])] {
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
            (200, format!(r#"{{"trash":{AVAILABLE},"open_with":{AVAILABLE},"commands":["Touch","Wrong"]}}"#))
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

        if !AVAILABLE {
            assert_eq!(ask(&s, "GET", "/books/1/trash").0, 501);
            assert_eq!(ask(&s, "POST", "/books/1/trash").0, 501);
            return assert!(there_is("book.zip"));
        }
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
            let trash = allowed && AVAILABLE;
            let actions = format!(r#"{{"trash":{trash},"open_with":false,"commands":[]}}"#);
            assert_eq!(ask(&s, "GET", "/actions"), (200, actions));
            for number in 0..3 {
                let why = "Only the desktop window can run commands.";
                assert_eq!(ask(&s, "POST", &format!("/books/1/commands/{number}")), refused(why));
            }
            let why = "Only the desktop window can open other programs.";
            assert_eq!(ask(&s, "POST", "/books/1/open-with"), refused(why));
            let trash = ["GET", "POST"].map(|method| ask(&s, method, "/books/1/trash"));
            if allowed {
                assert_eq!(trash.map(|a| a.0), if AVAILABLE { [200, 204] } else { [501, 501] });
            } else {
                let why = "Books cannot be moved to the trash from a browser. \
                           \"Settings\" in the desktop window can allow it.";
                assert_eq!(trash, [refused(why), refused(why)]);
            }
            assert_eq!(there_is("book.zip"), !(allowed && AVAILABLE));
            assert_eq!(there_is("Trash/files/book.zip"), allowed && AVAILABLE);
            std::thread::sleep(std::time::Duration::from_millis(200));
            assert!(!there_is("book.zip.touched"));
        }
    }
}
