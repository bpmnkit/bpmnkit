//! `export html` (S11): self-contained, escaped, byte-stable.
mod common;

use assert_cmd::Command;
use common::detailed;
use serde_json::Value;

fn export(dir: &std::path::Path) -> String {
    let o = Command::cargo_bin("landkit")
        .unwrap()
        .arg("--root")
        .arg(dir)
        .args(["export", "html"])
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8(o.stdout).unwrap()
}

fn data(html: &str) -> Value {
    let open = "<script type=\"application/json\" id=\"lk-data\">";
    let i = html.find(open).unwrap() + open.len();
    let j = html[i..].find("</script>").unwrap();
    serde_json::from_str(&html[i..i + j]).unwrap()
}

#[test]
fn page_is_self_contained() {
    let d = detailed();
    let html = export(d.path());
    assert!(html.starts_with("<!doctype html>"));
    assert!(html.contains("--bpmnkit-ds-")); // viewer.css (tokens + chrome)
    assert!(html.contains(".lk-node")); // VIEW_CSS
    assert!(html.contains("id=\"lk-app\""));
    // Only the SVG namespace may look like a URL.
    // The payload may carry user URLs (`repo:`); the shell around it may not.
    let i = html.find("id=\"lk-data\"").unwrap();
    let j = html[i..].find("</script>").unwrap() + i;
    let stripped =
        format!("{}{}", &html[..i], &html[j..]).replace("http://www.w3.org/2000/svg", "");
    assert!(
        !stripped.contains("http://") && !stripped.contains("https://"),
        "external URL"
    );
    assert!(!html.contains("src=\"") && !html.contains("href=\""));
    // Three <script> blocks open and close: payload and viewer.
    assert_eq!(html.matches("</script>").count(), 2);
}

#[test]
fn payload_holds_every_view() {
    let d = detailed();
    let p = data(&export(d.path()));
    assert_eq!(p["landkit"], 1);
    assert_eq!(p["live"], false);
    let views = p["views"].as_object().unwrap();
    let model_views = p["model"]["views"].as_object().unwrap();
    assert_eq!(views.len(), model_views.len());
    for (id, v) in views {
        assert!(v["svg"]
            .as_str()
            .unwrap()
            .contains(&format!("data-view=\"{id}\"")));
        assert!(v["nodes"].is_array() && v["edges"].is_array());
    }
    assert!(views.contains_key("index"));
}

#[test]
fn script_end_in_a_title_cannot_close_the_block() {
    let d = detailed();
    let f = d.path().join("main.land");
    let text = std::fs::read_to_string(&f).unwrap();
    let text = text.replacen("\"Web shop\"", "\"</script><b>x</b>\"", 1);
    assert!(
        text.contains("</script>"),
        "fixture has no `Web shop` title"
    );
    std::fs::write(&f, text).unwrap();
    let html = export(d.path());
    assert_eq!(html.matches("</script>").count(), 2);
    let p = data(&html);
    assert!(p["model"].to_string().contains("</script><b>x</b>"));
}

#[test]
fn export_is_byte_stable() {
    let d = detailed();
    assert_eq!(export(d.path()), export(d.path()));
}

#[test]
fn export_writes_a_file() {
    let d = detailed();
    let out = d.path().join("out/page.html");
    Command::cargo_bin("landkit")
        .unwrap()
        .arg("--root")
        .arg(d.path())
        .args(["export", "html", "-o"])
        .arg(&out)
        .assert()
        .success();
    assert!(std::fs::read_to_string(out).unwrap().contains("lk-data"));
}

/// The landing page embeds a committed export of the "Acme retail" fixture.
/// It must track the viewer and the exporter; rewrite it with
/// `LANDKIT_UPDATE_EXAMPLE=1 cargo test -p landkit --test html landing_example`.
#[test]
fn landing_example_is_fresh() {
    let d = detailed();
    let fresh = export(d.path());
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps/landing/public/landkit/example.html");
    if std::env::var_os("LANDKIT_UPDATE_EXAMPLE").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &fresh).unwrap();
        return;
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        committed == fresh,
        "apps/landing/public/landkit/example.html is stale; run with LANDKIT_UPDATE_EXAMPLE=1"
    );
}

/// The viewer renders what the payload holds, so the payload is redacted at the source: this
/// committed payload of a leaky landscape is what `packages/landkit-viewer/tests/secrets.test.ts`
/// mounts. Rewrite it with `LANDKIT_UPDATE_EXAMPLE=1 cargo test -p landkit --test html leak`.
#[test]
fn leak_payload_is_redacted_and_fresh() {
    let d = tempfile::TempDir::new().unwrap();
    // Intentionally fake placeholder credentials (sk_live_FAKEFAKE); not credentials.
    std::fs::write(
        d.path().join("main.land"),
        "system shop \"Shop sk_live_FAKEFAKE\" {\n  desc: \"key sk_live_FAKEFAKE\"\n  \
         secret key \"Key sk_live_FAKEFAKE\" { create: \"sk_live_FAKEFAKE\" }\n}\n\
         system psp \"PSP\"\nshop -> psp: pays sk_live_FAKEFAKE\n",
    )
    .unwrap();
    let fresh = serde_json::to_string_pretty(&data(&export(d.path()))).unwrap() + "\n";
    assert!(!fresh.contains("sk_live_"), "{fresh}");
    assert!(fresh.contains("REDACTED"), "{fresh}");
    let path = common::fixtures().join("leak-payload.json");
    if std::env::var_os("LANDKIT_UPDATE_EXAMPLE").is_some() {
        std::fs::write(&path, &fresh).unwrap();
        return;
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        committed == fresh,
        "leak-payload.json is stale; run with LANDKIT_UPDATE_EXAMPLE=1"
    );
}
