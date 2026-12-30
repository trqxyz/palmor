//! Dialogs and notifications from JavaScript. They need a desktop, so without the variable
//! `PALMOR_TEST_DESKTOP` (a folder with the file `a ф.txt`) only the refusals are tested.
//! `tests/desktop/run.sh` starts a pretend desktop and sets it.

use blitz_test_harness::Harness;
use palmor::{App, PalmorDocument, Permissions, Value, json};
use std::time::{Duration, Instant};

fn run(permissions: Permissions, code: &str) -> Value {
    let app = App::new("dev.palmor.desktop")
        .html("<p>page</p>")
        .permissions(permissions);
    let mut page = Harness::<PalmorDocument>::wrap(app.into_document());
    let code = format!(
        "import('palmor').then(async (palmor) => {{ {code} }})\
         .then((v) => globalThis.out = [v], (e) => globalThis.out = [e.message]); 0"
    );
    page.doc.eval(&code).unwrap();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        page.tick(0.016);
        if let Value::Array(mut out) = page.doc.eval("globalThis.out ?? null").unwrap() {
            return out.remove(0);
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("no answer");
}

#[test]
fn notifications_need_a_permission() {
    let out = run(Permissions::none(), "await palmor.notify('a', 'b')");
    assert!(out.as_str().unwrap().contains("Permissions::notifications"));
}

#[test]
fn unknown_options_are_named() {
    let out = run(
        Permissions::none(),
        "await palmor.dialog.open({ titel: 'x' })",
    );
    assert!(out.as_str().unwrap().contains("titel"), "{out}");
}

#[test]
fn asks_the_desktop() {
    let Ok(dir) = std::env::var("PALMOR_TEST_DESKTOP") else {
        eprintln!("skipped: no pretend desktop");
        return;
    };
    let code = "await palmor.notify('Title', 'a < b & c'); return 'shown'";
    assert_eq!(run(Permissions::none().notifications(), code), "shown");

    // Only the chosen file may be read
    let code = "
        const [file] = await palmor.dialog.open({ title: 'Pick', filters: { Text: ['txt'] } });
        const text = await palmor.fs.readText(file);
        const other = await palmor.fs.readText(file.replace('a ', 'b ')).catch(() => 'refused');
        return [file, text, other]";
    let file = format!("{dir}/a ф.txt");
    let expected = json!([file, "hello", "refused"]);
    assert_eq!(run(Permissions::none(), code), expected);

    let code = "
        const file = await palmor.dialog.save({ name: 'new.txt' });
        await palmor.fs.write(file, 'saved');
        return file";
    let file = format!("{dir}/new.txt");
    assert_eq!(run(Permissions::none(), code), file.as_str());
    assert_eq!(std::fs::read_to_string(file).unwrap(), "saved");

    let code = "return [await palmor.dialog.open({ title: 'cancel' }), \
                await palmor.dialog.save({ title: 'cancel' })]";
    assert_eq!(run(Permissions::none(), code), json!([[], null]));
}

#[test]
fn file_inputs_show_the_dialog() {
    let Ok(dir) = std::env::var("PALMOR_TEST_DESKTOP") else {
        eprintln!("skipped: no pretend desktop");
        return;
    };
    let app = App::new("dev.palmor.desktop").html(
        "<form><input id=f name=f type=file accept='.txt,image/*'></form><script>
        const f = document.querySelector('#f'), log = [];
        for (const kind of ['input', 'change']) f.addEventListener(kind, (e) => log.push(e.type));
        f.onchange = async () => {
            const [file] = f.files, reader = new FileReader();
            log.push(f.files === f.files, f.value, file.name, file.type, file.size, file.path,
                await file.text(), new FormData(f.form).get('f') === file);
            reader.onload = () => {
                log.push(reader.result);
                f.value = '';
                log.push(f.files.length);
                globalThis.out = log;
            };
            reader.readAsDataURL(file);
        };</script>",
    );
    let mut page = Harness::<PalmorDocument>::wrap(app.into_document());
    page.tick(0.016);
    page.click("#f");
    let start = Instant::now();
    let out = loop {
        page.tick(0.016);
        match page.doc.eval("globalThis.out ?? null").unwrap() {
            Value::Null if start.elapsed() < Duration::from_secs(10) => {}
            out => break out,
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    assert_eq!(page.doc.take_errors(), Vec::<String>::new());
    let path = format!("{dir}/a ф.txt");
    let expected = json!([
        "input",
        "change",
        true,
        "C:\\fakepath\\a ф.txt",
        "a ф.txt",
        "text/plain",
        5,
        path,
        "hello",
        true,
        "data:text/plain;base64,aGVsbG8=",
        0
    ]);
    assert_eq!(out, expected);
}
