use pintura_model::csv::{self, CsvRow};

#[test]
fn parses_rfc4180_csv_with_quotes_commas_newlines_and_blank_lines() {
    let input = " name , \" quoted , field \" , \"say \"\"hi\"\"\"\r\n\r\n10, \"multi\nline\", 30 \n";
    let rows = csv::parse(input, |line, msg| format!("{line}: {msg}")).unwrap();
    assert_eq!(
        rows,
        vec![
            CsvRow {
                line: 1,
                fields: vec![
                    "name".to_string(),
                    " quoted , field  ".to_string(),
                    "say \"hi\"".to_string(),
                ],
            },
            CsvRow {
                line: 3,
                fields: vec![
                    "10".to_string(),
                    "multi\nline".to_string(),
                    "30".to_string(),
                ],
            },
        ]
    );

    let clean = " name ,\" quoted , field \",\"say \"\"hi\"\"\"\n";
    let rows2 = csv::parse(clean, |line, msg| format!("{line}: {msg}")).unwrap();
    assert_eq!(
        rows2[0].fields,
        vec!["name", " quoted , field ", "say \"hi\""]
    );
}

#[test]
fn rejects_unquoted_quotes_and_unclosed_quotes() {
    let err1 = csv::parse("a,b\"c,d\n", |line, msg| (line, msg.to_string())).unwrap_err();
    assert_eq!(err1.0, 1);
    assert!(err1.1.contains("quote inside an unquoted field"));

    let err2 = csv::parse("a,b\n\"open\nnext", |line, msg| (line, msg.to_string())).unwrap_err();
    assert_eq!(err2.0, 2);
    assert_eq!(err2.1, "a quoted field is never closed");
}
