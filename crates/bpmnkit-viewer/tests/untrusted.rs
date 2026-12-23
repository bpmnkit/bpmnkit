//! Escaping stays linear in the document size.

use std::time::{Duration, Instant};

use bpmnkit_viewer::escape_xml_for_script;

#[test]
fn unterminated_sections_are_scanned_once() {
    for open in ["<![CDATA[", "<!--", "<!--<![CDATA["] {
        let xml = open.repeat(200_000);
        let t = Instant::now();
        assert_eq!(escape_xml_for_script(&xml).unwrap(), xml);
        assert!(
            t.elapsed() < Duration::from_secs(5),
            "{open}: {:?}",
            t.elapsed()
        );
    }
}
