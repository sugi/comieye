use std::{path::Path, process::Command};

fn page(program: &Path, book: &Path, library: Option<&str>) -> Result<Vec<u8>, String> {
    let mut command = Command::new(program);
    command.arg("page").arg(book).arg("1").env_remove("COMIEYE_PDFIUM");
    if let Some(l) = library {
        command.env("COMIEYE_PDFIUM", l);
    }
    let out = command.output().unwrap();
    if out.status.success() { Ok(out.stdout) } else { Err(String::from_utf8_lossy(&out.stderr).into()) }
}

#[test]
fn the_pdfium_library_is_found_or_named_in_the_error() {
    let dir = tempfile::tempdir().unwrap();
    let (text, images) = (dir.path().join("text.pdf"), dir.path().join("images.zip"));
    std::fs::write(&text, testbooks::pdf::texts(1, 288.0, 422.4).finish()).unwrap();
    let pages = testbooks::numbered(1, testbooks::SMALL, testbooks::Format::Jpeg, "jpg");
    std::fs::write(&images, testbooks::zip(&pages, false)).unwrap();
    let built = Path::new(env!("CARGO_BIN_EXE_comieye"));

    // In `lib` of the repository, two folders above the program.
    assert!(page(built, &text, None).unwrap().starts_with(&[0xff, 0xd8]));

    let lone = dir.path().join("comieye");
    std::fs::copy(built, &lone).unwrap();
    let error = page(&lone, &text, None).unwrap_err();
    assert!(error.contains("PDF books need libpdfium.so"), "{error}");
    let error = page(&lone, &text, Some("/none/libpdfium.so")).unwrap_err();
    assert!(error.contains("PDF books need /none/libpdfium.so"), "{error}");
    assert!(page(&lone, &images, None).is_ok());
}
