//! XML import hardening: reject DTD / entity declarations (XXE).

pub fn reject_xml_dtd(xml: &str) -> Result<(), String> {
    let lower = xml.to_ascii_lowercase();
    if lower.contains("<!doctype") || lower.contains("<!entity") {
        return Err("XML DOCTYPE / ENTITY declarations are not allowed".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::reject_xml_dtd;

    #[test]
    fn rejects_doctype_and_entity() {
        assert!(reject_xml_dtd("<!DOCTYPE foo [<!ENTITY xxe SYSTEM \"file:///etc/passwd\">]>").is_err());
        assert!(reject_xml_dtd("<root>ok</root>").is_ok());
    }
}
