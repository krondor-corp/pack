use uuid::Uuid;

use super::types::{Ref, RefEntity};

/// Parse a markdown link href of the form `ref:<entity>:<uuid>`.
///
/// Returns `None` if the `ref:` prefix is missing, the entity segment is
/// empty or contains uppercase, or the UUID does not parse. Entities the
/// registry does not recognise are still returned as
/// `RefEntity::Unknown(..)` so rendering degrades gracefully.
pub fn parse(href: &str) -> Option<Ref> {
    let rest = href.strip_prefix("ref:")?;
    let (entity, id) = rest.split_once(':')?;
    if entity.is_empty() {
        return None;
    }
    if entity.chars().any(|c| c.is_ascii_uppercase()) {
        return None;
    }
    let id = Uuid::parse_str(id).ok()?;
    Some(Ref {
        entity: RefEntity::parse(entity),
        id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const UUID: &str = "7f3a1e2c-1234-5678-9abc-def012345678";

    #[test]
    fn parses_known_doc() {
        let r = parse(&format!("ref:doc:{UUID}")).unwrap();
        assert_eq!(r.entity, RefEntity::Doc);
        assert_eq!(r.id.to_string(), UUID);
    }

    #[test]
    fn parses_known_user() {
        let r = parse(&format!("ref:user:{UUID}")).unwrap();
        assert_eq!(r.entity, RefEntity::User);
    }

    #[test]
    fn parses_known_widget() {
        let r = parse(&format!("ref:widget:{UUID}")).unwrap();
        assert_eq!(r.entity, RefEntity::Widget);
    }

    #[test]
    fn unknown_entity_roundtrips() {
        let r = parse(&format!("ref:note:{UUID}")).unwrap();
        assert_eq!(r.entity, RefEntity::Unknown("note".into()));
    }

    #[test]
    fn rejects_missing_scheme() {
        assert!(parse(&format!("doc:{UUID}")).is_none());
        assert!(parse(&format!("https://example.com/{UUID}")).is_none());
        assert!(parse("mailto:a@example.com").is_none());
    }

    #[test]
    fn rejects_missing_entity() {
        assert!(parse(&format!("ref::{UUID}")).is_none());
    }

    #[test]
    fn rejects_missing_uuid() {
        assert!(parse("ref:doc:").is_none());
        assert!(parse("ref:doc").is_none());
    }

    #[test]
    fn rejects_bad_uuid() {
        assert!(parse("ref:doc:not-a-uuid").is_none());
        assert!(parse("ref:doc:7f3a1e2c").is_none());
    }

    #[test]
    fn rejects_uppercase_entity() {
        assert!(parse(&format!("ref:Doc:{UUID}")).is_none());
        assert!(parse(&format!("ref:DOC:{UUID}")).is_none());
    }

    #[test]
    fn to_href_roundtrips() {
        let href = format!("ref:doc:{UUID}");
        let r = parse(&href).unwrap();
        assert_eq!(r.to_href(), href);
    }

    #[test]
    fn unknown_entity_to_href_roundtrips() {
        let href = format!("ref:note:{UUID}");
        let r = parse(&href).unwrap();
        assert_eq!(r.to_href(), href);
    }
}
