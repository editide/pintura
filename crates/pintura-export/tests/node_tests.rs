use pintura_export::node::dotnet_json;
use serde_json::json;

#[test]
fn numbers_are_spelled_as_dotnet_spells_them() {
    let spelled = [
        (json!(0.0001), "0.0001"),
        (json!(0.00001), "1E-05"),
        (json!(0.00001234), "1.234E-05"),
        (json!(1e-7), "1E-07"),
        (json!(-0.0), "-0"),
        (json!(1e15), "1000000000000000"),
        (json!(-2.5e15), "-2500000000000000"),
        (json!(9.9e16), "99000000000000000"),
        (json!(1e17), "1E+17"),
        (json!(1.5e20), "1.5E+20"),
    ];

    for (value, expected) in spelled {
        assert_eq!(dotnet_json(&value), expected);
    }
}
