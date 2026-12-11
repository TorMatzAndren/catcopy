use catcopy_core::{MAX_MEDIA_TYPE_LENGTH, MediaType};

#[test]
fn standard_media_types() {
    for value in [
        "text/plain",
        "text/html",
        "text/uri-list",
        "image/png",
        "image/jpeg",
        "application/json",
        "application/pdf",
        "application/gzip",
        "application/octet-stream",
    ] {
        let parsed: MediaType = value.parse().unwrap();

        assert_eq!(parsed.as_str(), value);
        assert_eq!(parsed.essence(), value);
    }
}

#[test]
fn application_specific_media_types() {
    for value in [
        "application/vnd.jarri.exec+json",
        "application/vnd.jarri.workspace+json",
        "application/vnd.jarri.research+zip",
        "application/x-catcopy",
        "application/problem+json",
    ] {
        let parsed: MediaType = value.parse().unwrap();

        assert_eq!(parsed.as_str(), value);
    }
}

#[test]
fn case_insensitive_type_normalization() {
    let value: MediaType = "TEXT/PLAIN; charset=UTF-8".parse().unwrap();

    assert_eq!(value.as_str(), "text/plain; charset=UTF-8");

    assert_eq!(value.essence(), "text/plain");
}

#[test]
fn parameter_values_are_preserved() {
    let original = "multipart/mixed; boundary=JarriBoundaryABC";

    let value: MediaType = original.parse().unwrap();

    assert_eq!(value.as_str(), original);
    assert_eq!(value.essence(), "multipart/mixed");
}

#[test]
fn quoted_parameter_values() {
    for original in [
        r#"text/plain; name="file with spaces.txt""#,
        r#"text/plain; name="a;b.txt""#,
        r#"text/plain; name="a\"b.txt""#,
        r#"text/plain; name="""#,
        r#"text/plain; name="a\\b.txt""#,
    ] {
        let value: MediaType = original.parse().unwrap();

        assert_eq!(value.as_str(), original);
        assert_eq!(value.essence(), "text/plain");
    }
}

#[test]
fn multiple_parameters() {
    let original = r#"text/plain; charset=UTF-8; name="report.txt""#;

    let value: MediaType = original.parse().unwrap();

    assert_eq!(value.as_str(), original);
}

#[test]
fn malformed_declarations_are_rejected() {
    for invalid in [
        "",
        "text",
        "/plain",
        "text/",
        "text//plain",
        "text/plain/extra",
        "text /plain",
        "text/plain;",
        "text/plain; charset",
        "text/plain; charset=",
        "text/plain; =UTF-8",
        "text/plain; charset=UTF 8",
        "text/plain; charset=UTF-8 extra",
        "text/plain; charset=UTF-8; CHARSET=ASCII",
        r#"text/plain; name="unfinished"#,
        r#"text/plain; name="x"garbage"#,
        "text/plain\n",
        "text/plain\r\n",
        "text/plain\0",
        "text/åäö",
        "*/*",
        "text/*",
        "application/*+json",
    ] {
        assert!(
            invalid.parse::<MediaType>().is_err(),
            "Accepted malformed declaration: {invalid:?}"
        );
    }
}

#[test]
fn metadata_length_is_bounded() {
    let prefix = "application/";

    let valid = format!(
        "{prefix}{}",
        "a".repeat(MAX_MEDIA_TYPE_LENGTH - prefix.len())
    );

    assert_eq!(valid.len(), MAX_MEDIA_TYPE_LENGTH);

    assert!(valid.parse::<MediaType>().is_ok());

    let oversized = format!("{valid}a");

    assert!(oversized.parse::<MediaType>().is_err());
}

#[test]
fn declaration_roundtrip() {
    let first: MediaType = r#"APPLICATION/JSON; name="Jarri report""#.parse().unwrap();

    let second: MediaType = first.to_string().parse().unwrap();

    assert_eq!(first, second);
}
