use nsh_firebase_ai::{JsonSchema, Schema, SchemaParams};

use crate::support::{code_of, vectors};

#[test]
fn the_schema_builders_write_their_vectors() {
    let plain = SchemaParams::default();
    let nullable = SchemaParams {
        nullable: true,
        ..SchemaParams::default()
    };
    let described = SchemaParams {
        description: Some("d".to_owned()),
        ..SchemaParams::default()
    };
    let size = vec![Schema::number(&plain), Schema::boolean(&plain)];
    let open_api = Schema::object(
        &plain,
        [
            ("kind", Schema::enum_string(&nullable, &["a", "b"])),
            ("many", Schema::array(&plain, Schema::integer(&plain))),
            ("name", Schema::string(&described)),
            ("size", Schema::any_of(&plain, size).unwrap()),
        ],
        &["size"],
    );
    let size = vec![JsonSchema::number(&plain), JsonSchema::boolean(&plain)];
    let many = JsonSchema::reference("#/$defs/x");
    let json = JsonSchema::object(
        &plain,
        [
            ("kind", JsonSchema::enum_string(&plain, &["a"])),
            ("many", JsonSchema::array(&plain, many)),
            ("name", JsonSchema::string(&nullable)),
            ("size", JsonSchema::any_of(size).unwrap()),
        ],
        &["size"],
    );
    let vectors = vectors("schemas");
    assert_eq!(*open_api.unwrap().as_json(), vectors["openApi"]);
    assert_eq!(*json.unwrap().as_json(), vectors["json"]);
}

#[test]
fn a_schema_that_cannot_be_is_refused() {
    let plain = SchemaParams::default();
    let refused = [
        code_of(Schema::object(&plain, [], &["none"])),
        code_of(JsonSchema::object(&plain, [], &["none"])),
        code_of(Schema::any_of(&plain, Vec::new())),
        code_of(JsonSchema::any_of(Vec::new())),
    ];
    for code in refused {
        assert_eq!(code.as_deref(), Some("ai/invalid-schema"));
    }
}
