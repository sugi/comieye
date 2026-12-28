//! The window of the desktop that lets the user choose a program for a file. Every desktop with
//! `xdg-desktop-portal` has one.

use std::{collections::HashMap, fs::File, os::fd::OwnedFd, path::Path};

use anyhow::{Context, Result, bail};
use futures_util::StreamExt;
use zbus::{
    Connection, Fd, MatchRule, MessageStream, OwnedObjectPath, OwnedVariant, Variant, message, proxy,
};

use crate::api::Words;

#[proxy(
    interface = "org.freedesktop.portal.OpenURI",
    default_service = "org.freedesktop.portal.Desktop",
    default_path = "/org/freedesktop/portal/desktop"
)]
trait OpenUri {
    fn open_file(
        &self,
        parent_window: &str,
        file: Fd<'_>,
        options: HashMap<&str, Variant<'_>>,
    ) -> zbus::Result<OwnedObjectPath>;
}

/// Shows the window and waits until it is closed.
pub async fn open_with(path: &Path, _: &Words) -> Result<()> {
    let bus = Connection::session().await.context("The desktop cannot be reached.")?;
    ask(&bus, path).await
}

/// The window closes when `bus` does, so this has to wait for the answer.
async fn ask(bus: &Connection, path: &Path) -> Result<()> {
    let file = OwnedFd::from(File::open(path)?);
    let rule = MatchRule::builder()
        .msg_type(message::Type::Signal)
        .interface("org.freedesktop.portal.Request")
        .member("Response")
        .build()?;
    // Before the call, because the answer can come at once.
    let mut answers = MessageStream::for_match_rule(rule, bus, None).await?;
    let portal = OpenUriProxy::new(bus).await?;
    let options = HashMap::from([("ask", Variant::from(true))]);
    let request = portal
        .open_file("", file.into(), options)
        .await
        .context("The desktop has no window for choosing a program. It comes with xdg-desktop-portal.")?;
    while let Some(m) = answers.next().await {
        let m = m?;
        if m.header().path().is_some_and(|p| *p == *request) {
            let (answer, _): (u32, HashMap<String, OwnedVariant>) = m.body().deserialize()?;
            // 0 is done, and 1 is closed by the user.
            if answer > 1 {
                bail!("The desktop could not open the book.");
            }
            return Ok(());
        }
    }
    bail!("The desktop ended the connection.")
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use zbus::{connection, interface, object_server::SignalEmitter};

    use super::*;

    const REQUEST: &str = "/org/freedesktop/portal/desktop/request/1/a";

    /// Answers with this number after an answer to somebody else.
    struct Portal(u32);

    #[interface(name = "org.freedesktop.portal.OpenURI")]
    impl Portal {
        async fn open_file(
            &self,
            _parent: String,
            file: zbus::OwnedFd,
            options: HashMap<String, OwnedVariant>,
            #[zbus(connection)] bus: &Connection,
        ) -> zbus::fdo::Result<OwnedObjectPath> {
            let mut text = String::new();
            File::from(OwnedFd::from(file)).read_to_string(&mut text).unwrap();
            assert_eq!((text.as_str(), bool::try_from(&options["ask"])), ("a book", Ok(true)));
            for (path, answer) in [("/other", 2), (REQUEST, self.0)] {
                let none = HashMap::<&str, Variant>::new();
                let to = SignalEmitter::new(bus, path)?;
                to.connection()
                    .emit_signal(
                        None::<&str>,
                        path,
                        "org.freedesktop.portal.Request",
                        "Response",
                        &(answer, none),
                    )
                    .await?;
            }
            Ok(OwnedObjectPath::try_from(REQUEST).unwrap())
        }
    }

    async fn answer(portal: Option<u32>) -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("本 1.zip");
        std::fs::write(&path, "a book")?;
        let (here, there) = std::os::unix::net::UnixStream::pair()?;
        let id = zbus::Guid::generate();
        let place = if portal.is_some() { "/org/freedesktop/portal/desktop" } else { "/elsewhere" };
        let desktop = connection::Builder::unix_stream(there)
            .server(id)
            .p2p()
            .serve_at(place, Portal(portal.unwrap_or(0)));
        let (_desktop, bus) =
            tokio::try_join!(desktop.build(), connection::Builder::unix_stream(here).p2p().build())?;
        ask(&bus, &path).await
    }

    #[tokio::test]
    async fn the_answer_of_the_desktop_is_awaited() {
        answer(Some(0)).await.unwrap();
        // Closed without choosing a program.
        answer(Some(1)).await.unwrap();
        assert!(answer(Some(2)).await.unwrap_err().to_string().contains("could not open"));
    }

    #[tokio::test]
    async fn a_desktop_without_the_portal_is_explained() {
        assert!(answer(None).await.unwrap_err().to_string().contains("xdg-desktop-portal"));
    }
}
