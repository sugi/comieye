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
    use std::{net::SocketAddr, path::PathBuf, sync::Arc};

    use comieye_core::{places::Places, settings::Settings};

    use super::{super::tests::answer, *};
    use crate::{books::Books, scan, server::AppState};

    /// A program with one book in a folder of its own, which is also the place of the trash.
    struct Program {
        dir: tempfile::TempDir,
        address: SocketAddr,
    }

    impl Program {
        fn new(caller: Caller, allow_delete_from_web: bool) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let places = Places::inside(dir.path().into());
            let books = Books::new(scan::options(&places));
            let mut settings = Settings::default();
            settings.library.allow_delete_from_web = allow_delete_from_web;
            for (name, run) in
                [("Touch", ["/bin/touch", "{path}.touched"]), ("Wrong", ["/no/such/program", ""])]
            {
                settings.commands.push(Command { name: name.into(), run: run.map(String::from).into() });
            }
            let state = Arc::new(
                AppState::new(places, settings, crate::caller::Access::Desktop("secret".into()), books)
                    .unwrap(),
            );
            let book = dir.path().join("book.zip");
            std::fs::write(&book, "not really a book").unwrap();
            assert_eq!(state.db.book_at(&book).unwrap(), 1);
            let listed = "INSERT INTO roots VALUES (1, '/books'); UPDATE books SET root_id = 1";
            state.db.write(|c| Ok(c.execute_batch(listed)?)).unwrap();
            let app = super::super::router().layer(Extension(caller)).with_state(state);
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let address = listener.local_addr().unwrap();
            std::thread::spawn(move || {
                tokio::runtime::Runtime::new().unwrap().block_on(async {
                    axum::serve(tokio::net::TcpListener::from_std(listener).unwrap(), app).await
                })
            });
            Self { dir, address }
        }

        /// Status and body of the answer.
        fn ask(&self, method: &str, path: &str) -> (u16, String) {
            let all = answer(self.address, method, path, "");
            let (head, body) = all.split_once("\r\n\r\n").unwrap();
            (head.split(' ').nth(1).unwrap().parse().unwrap(), body.into())
        }

        fn path(&self, name: &str) -> PathBuf {
            self.dir.path().join(name)
        }
    }

    #[test]
    fn the_desktop_can_do_everything() {
        let p = Program::new(Caller::Desktop, false);
        assert_eq!(
            p.ask("GET", "/actions"),
            (200, r#"{"trash":true,"open_with":true,"commands":["Touch","Wrong"]}"#.into())
        );
        assert_eq!(p.ask("POST", "/books/1/commands/0").0, 204);
        let start = std::time::Instant::now();
        while !p.path("book.zip.touched").exists() {
            assert!(start.elapsed().as_secs() < 10);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let (status, body) = p.ask("POST", "/books/1/commands/1");
        assert_eq!(status, 422);
        assert!(body.contains("/no/such/program"), "{body}");
        assert_eq!(p.ask("POST", "/books/1/commands/2").0, 404);
        assert_eq!(p.ask("POST", "/books/2/commands/0").0, 404);

        let contents = r#"{"folder":false,"link":false,"books":0,"files":1}"#;
        assert_eq!(p.ask("GET", "/books/1/trash"), (200, contents.into()));
        assert_eq!(p.ask("POST", "/books/1/trash").0, 204);
        assert!(!p.path("book.zip").exists());
        assert!(p.path("Trash/files/book.zip").exists());
        assert_eq!(p.ask("POST", "/books/1/trash").0, 422);
    }

    #[test]
    fn a_browser_never_runs_commands_and_needs_permission_for_the_trash() {
        for allowed in [false, true] {
            let p = Program::new(Caller::Web, allowed);
            let actions = format!(r#"{{"trash":{allowed},"open_with":false,"commands":[]}}"#);
            assert_eq!(p.ask("GET", "/actions"), (200, actions));
            for number in 0..3 {
                assert_eq!(p.ask("POST", &format!("/books/1/commands/{number}")).0, 403);
            }
            assert_eq!(p.ask("POST", "/books/1/open-with").0, 403);
            assert_eq!(p.ask("GET", "/books/1/trash").0, if allowed { 200 } else { 403 });
            assert_eq!(p.ask("POST", "/books/1/trash").0, if allowed { 204 } else { 403 });
            assert_eq!(p.path("book.zip").exists(), !allowed);
            assert_eq!(p.path("Trash/files/book.zip").exists(), allowed);
            std::thread::sleep(std::time::Duration::from_millis(200));
            assert!(!p.path("book.zip.touched").exists());
        }
    }
}
