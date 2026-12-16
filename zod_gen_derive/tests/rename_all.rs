//! `rename_all`: the schema must use the same casing as the wire.

use serde::{Deserialize, Serialize};
use zod_gen::ZodSchema as _;
use zod_gen_derive::ZodSchema;

#[derive(ZodSchema, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Camel {
    plan_id: String,
    completion_criteria: Vec<String>,
}

#[derive(ZodSchema, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExplicitWins {
    plan_id: String,
    #[serde(rename = "kept_as_is")]
    some_field: bool,
}

#[test]
fn camel_case_field_names_match_the_wire() {
    assert_eq!(
        Camel::zod_schema(),
        "z.object({\n  planId: z.string(),\n  completionCriteria: z.array(z.string())\n})"
    );
}

#[test]
fn an_explicit_rename_is_not_recased() {
    let schema = ExplicitWins::zod_schema();
    assert!(schema.contains("kept_as_is"), "{schema}");
    assert!(schema.contains("planId"), "{schema}");
}

#[test]
fn no_rename_all_keeps_rust_names() {
    #[derive(ZodSchema, Serialize, Deserialize)]
    struct Plain {
        plan_id: String,
    }
    assert_eq!(Plain::zod_schema(), "z.object({\n  plan_id: z.string()\n})");
}
